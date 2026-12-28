//! Comprueba en la PC real la prueba de internet, el ahorro de energía (lo cambia y lo repone) y el diagnóstico.
#[cfg(windows)]
use hotspot_core::{engine::Engine, net, outage, power};
#[cfg(windows)]
fn main() {
    println!("internet por la ruta normal: {}", outage::reachable(None));
    for a in net::adapters().unwrap().iter().filter(|a| a.up && a.internet) {
        println!("  por {}: {}", a.name, outage::reachable(Some(a.index)));
    }
    match power::current().unwrap() {
        Some(p) => {
            let r = power::full(&p);
            let mid = power::current();
            power::restore(&p);
            println!("ahorro previo {}/{}; cambio {r:?}; durante {mid:?}; repuesto {}", p.ac, p.dc, power::current().unwrap() == Some(p.clone()));
        }
        None => println!("el Wi-Fi ya estaba sin ahorro"),
    }
    // Carpeta aparte: no toca los ajustes guardados de la app.
    std::env::set_var("LOCALAPPDATA", std::env::temp_dir().join("DaleWifi-prueba"));
    let e = Engine::new();
    std::thread::sleep(std::time::Duration::from_secs(2));
    println!("{}", std::fs::read_to_string(e.diagnostic("prueba").unwrap()).unwrap());
}
#[cfg(not(windows))]
fn main() {}
