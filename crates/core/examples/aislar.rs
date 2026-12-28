//! Comprueba en Windows que un dispositivo aislado no abre programas de la PC y sí los puertos necesarios.
//! `aislar <salida> <ip de esta PC>`: la PC hace de dispositivo y se conecta a sí misma por esa IP.
use hotspot_core::wfp::{rules, Policy, Wfp};
use std::{io::Write, net::*, time::Duration};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let log = a[1].clone() + ".error";
    std::panic::set_hook(Box::new(move |p| drop(std::fs::write(&log, p.to_string()))));
    let ip: Ipv4Addr = a[2].parse().unwrap();
    let mut f = std::fs::File::create(&a[1]).unwrap();
    let (x, y) = (TcpListener::bind((ip, 0)).unwrap(), TcpListener::bind((ip, 0)).unwrap());
    let (px, py) = (x.local_addr().unwrap(), y.local_addr().unwrap());
    let go = |p| TcpStream::connect_timeout(&p, Duration::from_millis(800)).is_ok();
    let mut w = Wfp::open_test().unwrap();
    let base = || Policy { private_if: 0, allow_internet: true, allow_pc: true, vpn_only: false, vpn_if: None, blocked: &[], isolated: &[], gateway: ip, proxy: None };
    let mac = [2, 0, 0, 0, 0, 7];
    for (n, r) in [
        ("libre", vec![]),
        ("aislado", rules(&Policy { isolated: &[(mac, ip)], ..base() })),
        ("sin acceso a la PC, permitido el segundo", rules(&Policy { allow_pc: false, proxy: Some(py.port()), ..base() })),
        ("libre", vec![]),
    ] {
        let k = w.apply(&r);
        let _ = writeln!(f, "{n}: primero {} segundo {} {k:?}", go(px), go(py));
    }
}
