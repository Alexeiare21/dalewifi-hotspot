//! Comprueba que Windows muestra los avisos: `cargo run -p hotspot-core --example aviso`
#[cfg(windows)]
use hotspot_core::notice::{register, show, Notice};
#[cfg(windows)]
fn main() {
    register(include_bytes!("../../../app/icons/icon.png")).expect("registro");
    let r = show(&Notice { title: "Dispositivo conectado".into(), body: "Prueba <b>&\" de DaleWifi Hotspot".into() });
    println!("{r:?}");
    // El aviso se entrega en segundo plano.
    std::thread::sleep(std::time::Duration::from_secs(3));
}
#[cfg(not(windows))]
fn main() {}
