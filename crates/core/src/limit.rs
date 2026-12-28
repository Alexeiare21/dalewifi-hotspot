//! Límite de velocidad por dispositivo, sin instalar ningún driver. En Linux los aplica `shape.rs` con `tc`.
//! En Windows cuenta lo que pasa y corta el reenvío unos milisegundos cuando se gasta el crédito; TCP se adapta a esa velocidad.
//! El regulador de Windows (Psched) no sirve: ignora el tráfico reenviado.
use crate::traffic::Count;
use std::{
    collections::HashMap,
    net::Ipv4Addr,
    sync::{Arc, Mutex},
};

#[cfg(target_os = "linux")]
pub use crate::shape::Gate;
#[cfg(windows)]
pub use gate::Gate;

/// Límites en bytes por segundo; 0 es libre.
pub type Limits = Arc<Mutex<HashMap<Ipv4Addr, ([u8; 6], Count)>>>;

/// Un dispositivo con lo que pide y lo que está usando, en bytes por segundo.
pub struct Demand {
    pub ip: Ipv4Addr,
    pub mac: [u8; 6],
    pub limit: Count,
    pub priority: bool,
    pub rate: Count,
}

/// Uso de un dispositivo prioritario a partir del cual los demás ceden paso.
pub const BUSY: Count = Count { down: 50_000, up: 12_000 };
/// Lo que siempre conserva cada uno de los demás.
const FLOOR: Count = Count { down: 62_500, up: 25_000 };

/// Reparte: cada uno con su límite y, si `yielding`, los no prioritarios se quedan juntos con el 30 % de `peak`.
pub fn shares(list: &[Demand], yielding: Count, peak: Count) -> HashMap<Ipv4Addr, ([u8; 6], Count)> {
    let active = list.iter().filter(|d| !d.priority && d.rate != Count::default()).count().max(1) as u64;
    let cap = |on: u64, peak: u64, floor: u64| if on > 0 { (peak * 3 / 10 / active).max(floor) } else { 0 };
    let caps = Count { down: cap(yielding.down, peak.down, FLOOR.down), up: cap(yielding.up, peak.up, FLOOR.up) };
    let min = |a: u64, b: u64| if a == 0 || b == 0 { a.max(b) } else { a.min(b) };
    list.iter()
        .filter_map(|d| {
            let c = if d.priority { d.limit } else { Count { down: min(d.limit.down, caps.down), up: min(d.limit.up, caps.up) } };
            (c != Count::default()).then_some((d.ip, (d.mac, c)))
        })
        .collect()
}

#[cfg(windows)]
mod gate {
    use super::Limits;
    use crate::{
        lock,
        traffic::Counts,
        wfp::{Cond, Rule, Wfp},
        Res,
    };
    use std::{
        collections::HashMap,
        net::Ipv4Addr,
        sync::{
            atomic::{AtomicBool, Ordering::Relaxed},
            Arc, Mutex,
        },
        time::{Duration, Instant},
    };

    /// Segundos de crédito que se pueden ahorrar. TCP se detiene tras cada corte y sin ahorro no llegaría a la velocidad pedida.
    const SPARE: f64 = 0.75;
    /// Mínimo para que un límite muy bajo deje pasar unos cuantos paquetes seguidos.
    const PACKETS: f64 = 32_000.0;

    /// Crédito de bytes de un sentido.
    #[derive(Debug)]
    struct Bucket {
        rate: f64,
        credit: f64,
        open: bool,
        last: u64,
        /// En la subida, lo que llega con el paso cerrado se cuenta pero se descarta: no se cobra.
        /// En la bajada solo se cuenta lo que sale, así que siempre se cobra.
        up: bool,
    }

    impl Bucket {
        fn new(rate: u64, seen: u64, up: bool) -> Bucket {
            Bucket { rate: rate as f64, credit: 0.0, open: true, last: seen, up }
        }
        /// Devuelve si el paso debe estar abierto durante el próximo intervalo.
        fn step(&mut self, total: u64, dt: f64) -> bool {
            if self.open || !self.up {
                self.credit -= total.saturating_sub(self.last) as f64;
            }
            self.last = total;
            self.credit = (self.credit + self.rate * dt).min((self.rate * SPARE).max(PACKETS));
            self.open = self.credit > 0.0;
            self.open
        }
    }

    pub struct Gate {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
        pub limits: Limits,
        pub error: Arc<Mutex<Option<String>>>,
    }

    impl Gate {
        pub fn start(_dev: &str, counts: Counts) -> Res<Gate> {
            let mut wfp = Wfp::open_limits()?;
            let stop = Arc::new(AtomicBool::new(false));
            let limits: Limits = Default::default();
            let error: Arc<Mutex<Option<String>>> = Default::default();
            let (f, l, e) = (stop.clone(), limits.clone(), error.clone());
            let thread = std::thread::spawn(move || {
                let mut buckets: HashMap<(Ipv4Addr, bool), Bucket> = HashMap::new();
                let mut t = Instant::now();
                while !f.load(Relaxed) {
                    let want = lock(&l).clone();
                    std::thread::sleep(Duration::from_millis(if want.is_empty() { 300 } else { 5 }));
                    let dt = t.elapsed().as_secs_f64();
                    t = Instant::now();
                    let seen = lock(&counts).clone();
                    let mut rules = vec![];
                    for (ip, (mac, c)) in &want {
                        let s = seen.get(ip).copied().unwrap_or_default();
                        for (up, rate, total) in [(false, c.down, s.down), (true, c.up, s.up)] {
                            if rate == 0 {
                                buckets.remove(&(*ip, up));
                                continue;
                            }
                            let b = buckets.entry((*ip, up)).or_insert_with(|| Bucket::new(rate, total, up));
                            b.rate = rate as f64;
                            if !b.step(total, dt) {
                                let c = if up { Cond::FromMac(*mac) } else { Cond::ToMac(*mac) };
                                rules.push(Rule { weight: 15, permit: false, conds: vec![c] });
                            }
                        }
                    }
                    buckets.retain(|(ip, _), _| want.contains_key(ip));
                    rules.sort_by_key(|r| format!("{:?}", r.conds));
                    if let Err(x) = wfp.apply(&rules) {
                        *lock(&e) = Some(x);
                    }
                }
            });
            Ok(Gate { stop, thread: Some(thread), limits, error })
        }
    }

    impl Drop for Gate {
        fn drop(&mut self) {
            self.stop.store(true, Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn el_credito_respeta_la_velocidad() {
            // Llegan 10 MB/s y se piden 250 kB/s durante 20 s.
            let mut b = Bucket::new(250_000, 0, true);
            let (mut total, mut passed) = (0u64, 0u64);
            for _ in 0..4000 {
                let open = b.open;
                total += 50_000;
                if open {
                    passed += 50_000;
                }
                b.step(total, 0.005);
            }
            let rate = passed as f64 / 20.0;
            assert!((225_000.0..275_000.0).contains(&rate), "{rate}");
        }
        #[test]
        fn por_debajo_del_limite_no_corta() {
            let mut b = Bucket::new(250_000, 0, false);
            b.step(0, 0.005);
            assert!((1..2000).all(|i| b.step(i * 1000, 0.005)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn la_prioridad_hace_ceder_a_los_demas() {
        let c = |down, up| Count { down, up };
        let d = |n, priority, limit, rate| Demand { ip: Ipv4Addr::new(192, 168, 137, n), mac: [n; 6], limit, priority, rate };
        let list = [d(10, true, c(0, 0), c(400_000, 0)), d(11, false, c(0, 0), c(300_000, 0)), d(12, false, c(80_000, 0), c(90_000, 0)), d(13, false, c(0, 0), c(0, 0))];
        let ip = |n| Ipv4Addr::new(192, 168, 137, n);
        let calm = shares(&list, c(0, 0), c(1_000_000, 0));
        assert_eq!(calm.len(), 1);
        assert_eq!(calm[&ip(12)].1, c(80_000, 0));
        let busy = shares(&list, c(1, 0), c(1_000_000, 0));
        assert!(!busy.contains_key(&ip(10)));
        assert_eq!(busy[&ip(11)].1, c(150_000, 0));
        assert_eq!(busy[&ip(12)].1, c(80_000, 0));
        // Con una red lenta nadie baja del mínimo.
        assert_eq!(shares(&list, c(1, 0), c(100_000, 0))[&ip(11)].1, c(62_500, 0));
    }
}
