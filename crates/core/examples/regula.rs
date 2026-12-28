//! Mide los límites de velocidad con tráfico reenviado real. Requiere administrador.
//! `regula <salida> <ip del equipo> <kB/s> <puerta> <parte del nombre del adaptador>`
//! El equipo debe estar descargando y subiendo durante la prueba (sirve una distribución de WSL).
#[cfg(windows)]
use hotspot_core::{limit::Gate, net, traffic::{Count, Meter}};
#[cfg(windows)]
use std::{io::Write, net::Ipv4Addr, thread::sleep, time::Duration};

#[cfg(windows)]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let log = format!("{}.error", a[1]);
    std::panic::set_hook(Box::new(move |p| { let _ = std::fs::write(&log, p.to_string()); }));
    let (ip, rate, gw): (Ipv4Addr, u64, Ipv4Addr) = (a[2].parse().unwrap(), a[3].parse::<u64>().unwrap() * 1000, a[4].parse().unwrap());
    let mut f = std::fs::File::create(&a[1]).unwrap();
    let mut say = |s: String| { let _ = writeln!(f, "{s}"); let _ = f.flush(); };
    let ad = net::adapters().unwrap().into_iter().find(|x| x.name.contains(&a[5])).expect("no existe el adaptador");
    say(format!("adaptador {} {}", ad.name, ad.id));
    let m = Meter::start(gw, &ad.id, &net::mac(ad.index)).unwrap();
    let gate = Gate::start("", m.counts.clone()).unwrap();
    let mac = net::neighbors(ad.index).into_iter().find(|n| n.ip == ip).map(|n| net::parse_mac(&n.mac)).expect("sin MAC");
    say(format!("mac {mac:02X?}"));
    let total = || m.counts.lock().unwrap().get(&ip).copied().unwrap_or_default();
    // Espera a que el dispositivo descargue de verdad.
    let t = std::time::Instant::now();
    let mut calm = 0;
    while calm < 2 {
        let b = total().down;
        sleep(Duration::from_secs(1));
        calm = if total().down - b > 40_000 { calm + 1 } else { 0 };
        if t.elapsed() > Duration::from_secs(900) { return say("no hubo descarga".into()); }
    }
    // Dos tandas por límite: la primera incluye la adaptación de TCP.
    for (mode, div) in [("libre", 0), ("limite", 1), ("limite", 1), ("limite/4", 4), ("limite/4", 4), ("libre", 0)] {
        {
            let mut l = gate.limits.lock().unwrap();
            l.clear();
            if div > 0 { l.insert(ip, (mac, Count { down: rate / div, up: rate / div })); }
        }
        let (mut d, mut u) = (vec![], vec![]);
        for _ in 0..4 {
            let x = total();
            sleep(Duration::from_secs(1));
            let y = total();
            d.push(((y.down - x.down) / 1000).to_string());
            u.push(((y.up - x.up) / 1000).to_string());
        }
        say(format!("{mode}: bajada {} | subida {} kB/s | medidor {:?} error {:?}", d.join(" "), u.join(" "), m.counts.lock().unwrap().get(&ip), gate.error.lock().unwrap()));
    }
    say(format!("puntos {}\nfin", m.points()));
}
#[cfg(not(windows))]
fn main() {}
