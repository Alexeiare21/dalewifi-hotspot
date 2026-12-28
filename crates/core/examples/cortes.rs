//! Compara pérdidas y latencia de la PC con el hotspot apagado y encendido, en bloques alternos.
//! Sin administrador mide solo el punto de acceso; con administrador, también VPN y NAT.
use hotspot_core::{config::Config, engine::Engine, nat};
use std::{fmt::Write, thread::{sleep, spawn}, time::Duration};

/// 12 segundos de pings a cada destino: (perdidos, media ms, máximo ms).
fn sample(ip: &'static str) -> (usize, u64, u64) {
    let jobs: Vec<_> = (0..24)
        .map(|i| {
            spawn(move || {
                sleep(Duration::from_millis(i * 500));
                let o = nat::run("ping", &["-n", "1", "-w", "2500", ip]).ok()?;
                let l = o.lines().find(|l| l.contains("TTL="))?;
                let n = l.split("ms").next()?.rsplit(['=', '<']).next()?;
                n.trim().parse::<u64>().ok()
            })
        })
        .collect();
    let r: Vec<Option<u64>> = jobs.into_iter().map(|j| j.join().unwrap()).collect();
    let ok: Vec<u64> = r.iter().flatten().copied().collect();
    (r.len() - ok.len(), ok.iter().sum::<u64>() / ok.len().max(1) as u64, ok.iter().max().copied().unwrap_or(0))
}

fn main() {
    let mut out = String::new();
    // Carpeta aparte: no toca los ajustes guardados de la app.
    std::env::set_var("LOCALAPPDATA", std::env::temp_dir().join("DaleWifi-prueba"));
    let e = Engine::new();
    let source = if nat::elevated() { "auto" } else { "none" };
    e.save_all(Config { ssid: "DaleWifi-prueba".into(), source: source.into(), ..Default::default() }, Default::default()).unwrap();
    for on in [false, true, false, true] {
        if on {
            e.start().unwrap();
        } else {
            e.stop();
        }
        sleep(Duration::from_secs(2));
        let (a, b) = (spawn(|| sample("192.168.1.1")), spawn(|| sample("1.1.1.1")));
        let _ = writeln!(out, "hotspot={on} compartir={source} router(perdidos,media,max)={:?} vpn={:?}", a.join().unwrap(), b.join().unwrap());
    }
    e.stop();
    println!("{out}");
    if let Some(p) = std::env::args().nth(1) {
        std::fs::write(p, out).unwrap();
    }
}
