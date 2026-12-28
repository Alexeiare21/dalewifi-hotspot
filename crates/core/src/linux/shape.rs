//! Límite de velocidad por dispositivo con el regulador de tráfico del kernel (`tc`).
//! La bajada espera en una cola; la subida que se pasa se descarta y TCP se adapta.
use crate::{
    limit::Limits,
    lock, nat,
    traffic::{Count, Counts},
    Res,
};
use std::{
    collections::HashMap,
    net::Ipv4Addr,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::Duration,
};

pub struct Gate {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub limits: Limits,
    pub error: Arc<Mutex<Option<String>>>,
}

type Rates = HashMap<Ipv4Addr, Count>;

/// Órdenes para pasar de unos límites a otros. Las primeras preparan las colas; `None` si no hay nada que hacer.
fn plan(dev: &str, old: &Rates, new: &Rates) -> Option<String> {
    if old == new {
        return None;
    }
    let mut t = String::new();
    if old.is_empty() {
        t += &format!("qdisc replace dev {dev} root handle 1: htb default 0\nqdisc replace dev {dev} handle ffff: ingress\n");
    }
    let mut ips: Vec<_> = old.keys().chain(new.keys()).collect();
    ips.sort();
    ips.dedup();
    for ip in ips {
        // Un número por dispositivo, distinto en toda la red /24.
        let n = ip.octets()[3] as u32 + 1;
        let (a, b) = (old.get(ip).copied().unwrap_or_default(), new.get(ip).copied().unwrap_or_default());
        if a.down != b.down {
            if b.down == 0 {
                t += &format!("filter del dev {dev} parent 1: protocol ip prio {n}\nclass del dev {dev} classid 1:{n:x}\n");
            } else {
                let r = b.down * 8;
                t += &format!("class replace dev {dev} parent 1: classid 1:{n:x} htb rate {r}bit ceil {r}bit burst 16k cburst 16k quantum 1514\n");
                if a.down == 0 {
                    t += &format!("qdisc replace dev {dev} parent 1:{n:x} fq_codel\n");
                    t += &format!("filter add dev {dev} parent 1: protocol ip prio {n} u32 match ip dst {ip}/32 flowid 1:{n:x}\n");
                }
            }
        }
        if a.up != b.up {
            if a.up != 0 {
                t += &format!("filter del dev {dev} parent ffff: protocol ip prio {n}\n");
            }
            if b.up != 0 {
                // Un cuarto de segundo de margen: con menos, TCP no llega a la velocidad pedida.
                let burst = (b.up / 4).max(32_000);
                t += &format!(
                    "filter add dev {dev} parent ffff: protocol ip prio {n} u32 match ip src {ip}/32 police rate {}bit burst {burst} mtu 64k drop flowid :1\n",
                    b.up * 8
                );
            }
        }
    }
    if new.is_empty() {
        t = format!("qdisc del dev {dev} root\nqdisc del dev {dev} ingress\n");
    }
    Some(t)
}

impl Gate {
    pub fn start(dev: &str, _: Counts) -> Res<Gate> {
        nat::run("tc", &["-V"]).map_err(|e| format!("Límite de velocidad: {e}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let limits: Limits = Default::default();
        let error: Arc<Mutex<Option<String>>> = Default::default();
        let (f, l, e, dev) = (stop.clone(), limits.clone(), error.clone(), dev.to_string());
        let thread = std::thread::spawn(move || {
            let mut now = Rates::new();
            while !f.load(Relaxed) {
                let want: Rates = lock(&l).iter().map(|(ip, (_, c))| (*ip, *c)).collect();
                if let Some(t) = plan(&dev, &now, &want) {
                    // Si algo falla se empieza de cero en la próxima vuelta, sin colas a medias.
                    now = match nat::feed("tc", &["-batch", "-"], &t) {
                        Ok(_) => want,
                        Err(x) => {
                            *lock(&e) = Some(format!("Límite de velocidad: {x}"));
                            let _ = nat::feed("tc", &["-force", "-batch", "-"], &plan(&dev, &want, &Rates::new()).unwrap_or_default());
                            std::thread::sleep(Duration::from_secs(5));
                            Rates::new()
                        }
                    };
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            if !now.is_empty() {
                let _ = nat::feed("tc", &["-force", "-batch", "-"], &plan(&dev, &now, &Rates::new()).unwrap_or_default());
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
    fn cambia_solo_lo_necesario() {
        let ip = Ipv4Addr::new(192, 168, 137, 10);
        let r = |down, up| Rates::from([(ip, Count { down, up })]);
        let none = Rates::new();
        assert!(plan("ap", &none, &none).is_none());
        let first = plan("ap", &none, &r(125_000, 25_000)).unwrap();
        assert!(first.starts_with("qdisc replace dev ap root") && first.contains("rate 1000000bit") && first.contains("police rate 200000bit"));
        // Cambiar la velocidad no vuelve a crear las colas ni el filtro.
        let next = plan("ap", &r(125_000, 25_000), &r(250_000, 25_000)).unwrap();
        assert!(!next.contains("qdisc") && !next.contains("filter") && next.contains("rate 2000000bit"));
        assert!(plan("ap", &r(1, 1), &none).unwrap().contains("qdisc del dev ap root"));
    }
}
