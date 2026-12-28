//! Diagnóstico: qué ve el medidor en el adaptador del hotspot mientras se hace ping a un dispositivo.
//! `mira <salida> <ip> <puerta> <parte del nombre del adaptador>`
#[cfg(windows)]
use hotspot_core::{net, traffic::Meter};
#[cfg(windows)]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let ad = net::adapters().unwrap().into_iter().find(|x| x.name.contains(&a[4])).expect("no existe el adaptador");
    let out = match Meter::start(a[3].parse().unwrap(), &ad.id, &net::mac(ad.index)) {
        Ok(m) => {
            let p = std::process::Command::new("ping").args(["-n", "5", "-w", "1500", &a[2]]).output();
            std::thread::sleep(std::time::Duration::from_secs(1));
            format!("{}\nping ok {}", m.points(), p.is_ok_and(|p| p.status.success()))
        }
        Err(e) => e,
    };
    std::fs::write(&a[1], out).unwrap();
}
#[cfg(not(windows))]
fn main() {}
