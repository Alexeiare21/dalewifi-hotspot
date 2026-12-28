//! Prueba de `net::pin`. `fija <salida> <parte del nombre del adaptador> <ip> <mac>`
use hotspot_core::net;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (ip, mac) = (a[3].parse().unwrap(), net::parse_mac(&a[4]));
    let i = net::adapters().unwrap().into_iter().find(|x| x.name.contains(&a[2])).expect("no existe el adaptador").index;
    let state = |ip| net::neighbors(i).into_iter().find(|n| n.ip == ip).map(|n| (n.mac, n.permanent));
    let mut out = format!("antes {:?}\n", state(ip));
    out += &format!("fijar {:?} -> {:?}\n", net::pin(i, ip, mac), state(ip));
    // Con una dirección inventada: cambiar de aparato, mudarse de IP y soltarla.
    let (x, y) = (std::net::Ipv4Addr::from(u32::from(ip) | 0xF0), std::net::Ipv4Addr::from(u32::from(ip) | 0xF1));
    let (m, k) = ([2, 0, 0, 0, 0, 1], [2, 0, 0, 0, 0, 2]);
    out += &format!("nueva {:?} -> {:?}\n", net::pin(i, x, m), state(x));
    out += &format!("otro aparato {:?} -> {:?}\n", net::pin(i, x, k), state(x));
    out += &format!("se muda {:?} -> {:?} y {:?}\n", net::pin(i, y, k), state(x), state(y));
    net::unpin(i, y);
    out += &format!("suelta -> {:?}\nsigue {:?}\n", state(y), state(ip));
    std::fs::write(&a[1], out).unwrap();
}
