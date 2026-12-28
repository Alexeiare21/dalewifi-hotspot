//! Adaptadores, rutas y vecinos en Linux, con /sys, `ip` y netlink.
use crate::{nat::run, Res};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, fs, net::Ipv4Addr, os::fd::AsRawFd, path::Path};

/// Interfaz propia del hotspot. El paquete la excluye de NetworkManager por este nombre.
pub const AP: &str = "dalewifi0";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Wifi,
    Ethernet,
    Vpn,
    Mobile,
    Bluetooth,
    Virtual,
    Hotspot,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Adapter {
    /// Nombre de la interfaz, como `wlp2s0`.
    pub id: String,
    pub index: u32,
    pub name: String,
    pub desc: String,
    pub kind: Kind,
    pub up: bool,
    pub ipv4: Option<Ipv4Addr>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    /// Tiene ruta a todo internet (0.0.0.0/0, o el par /1 que usa OpenVPN), en cualquier tabla.
    pub internet: bool,
}

/// Lo que /sys cuenta de una interfaz.
struct Facts<'a> {
    dev: &'a str,
    devtype: &'a str,
    driver: &'a str,
    /// ARPHRD_*
    arp: u32,
    wireless: bool,
    hardware: bool,
}

fn classify(f: &Facts) -> Kind {
    let named = |l: &[&str]| l.iter().any(|p| f.dev.starts_with(p));
    if f.dev == AP {
        Kind::Hotspot
    } else if f.wireless {
        Kind::Wifi
    } else if f.devtype == "bluetooth" {
        Kind::Bluetooth
    } else if f.devtype == "wwan" || matches!(f.driver, "rndis_host" | "ipheth" | "cdc_ncm" | "cdc_mbim" | "qmi_wwan") {
        Kind::Mobile
    } else if f.devtype == "wireguard" || matches!(f.arp, 512 | 65534) || named(&["tun", "tap", "wg", "zt", "nordlynx", "proton", "tailscale"]) {
        Kind::Vpn
    } else if f.hardware || matches!(f.devtype, "bond" | "vlan" | "team") {
        Kind::Ethernet
    } else {
        Kind::Virtual
    }
}

fn text(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default().trim().to_string()
}

fn sys(dev: &str, file: &str) -> String {
    text(format!("/sys/class/net/{dev}/{file}"))
}

/// Fabricante y modelo, según la base de datos de udev.
fn model(index: u32) -> String {
    let t = text(format!("/run/udev/data/n{index}"));
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("E:{k}="))).unwrap_or_default().to_string();
    let m = get("ID_MODEL_FROM_DATABASE");
    if m.is_empty() { get("ID_VENDOR_FROM_DATABASE") } else { m }
}

fn json(args: &[&str]) -> Vec<Value> {
    run("ip", &[&["-j", "-4"][..], args].concat()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn ip_of(v: &Value, key: &str) -> Option<Ipv4Addr> {
    v[key].as_str()?.parse().ok()
}

/// Interfaces con ruta completa a internet y su router. WireGuard pone la suya en una tabla aparte.
fn default_routes(routes: &[Value]) -> HashMap<String, Option<Ipv4Addr>> {
    let mut bits: HashMap<String, (u8, Option<Ipv4Addr>)> = HashMap::new();
    for r in routes {
        let Some(dev) = r["dev"].as_str() else { continue };
        if !matches!(r["type"].as_str(), None | Some("unicast")) {
            continue;
        }
        let b = match r["dst"].as_str() {
            Some("default" | "0.0.0.0/0") => 3,
            Some("0.0.0.0/1") => 1,
            Some("128.0.0.0/1") => 2,
            _ => continue,
        };
        let e = bits.entry(dev.into()).or_default();
        e.0 |= b;
        e.1 = e.1.or(ip_of(r, "gateway"));
    }
    bits.into_iter().filter(|(_, b)| b.0 == 3).map(|(d, b)| (d, b.1)).collect()
}

/// Líneas de `resolvectl dns`: «Link 3 (wlan0): 192.168.1.1 fe80::1».
fn link_dns(t: &str) -> HashMap<String, Vec<Ipv4Addr>> {
    t.lines()
        .filter_map(|l| {
            let (head, list) = l.strip_prefix("Link ")?.split_once("):")?;
            let v: Vec<_> = list.split_whitespace().filter_map(|x| x.split(['#', '%']).next()?.parse().ok()).collect();
            Some((head.split_once('(')?.1.to_string(), v))
        })
        .collect()
}

/// Servidores de un resolv.conf, sin los que apuntan a esta misma PC.
fn conf_dns(t: &str) -> Vec<Ipv4Addr> {
    t.lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver")?.trim().parse::<Ipv4Addr>().ok())
        .filter(|i| !i.is_loopback())
        .collect()
}

pub fn adapters() -> Res<Vec<Adapter>> {
    let routes = default_routes(&json(&["route", "show", "table", "all"]));
    let mut ips: HashMap<String, Ipv4Addr> = HashMap::new();
    for l in json(&["addr", "show"]) {
        let (Some(dev), Some(list)) = (l["ifname"].as_str(), l["addr_info"].as_array()) else { continue };
        let all: Vec<_> = list.iter().filter_map(|a| ip_of(a, "local")).collect();
        // Una dirección real tiene prioridad sobre la automática 169.254.x.x.
        if let Some(i) = all.iter().find(|i| !i.is_link_local()).or(all.first()) {
            ips.insert(dev.into(), *i);
        }
    }
    let per_link = run("resolvectl", &["dns"]).map(|t| link_dns(&t)).unwrap_or_default();
    let global = ["/run/NetworkManager/no-stub-resolv.conf", "/etc/resolv.conf"].iter().map(|p| conf_dns(&text(p))).find(|v| !v.is_empty()).unwrap_or_default();

    let list = fs::read_dir("/sys/class/net").map_err(|e| format!("No se pudieron leer los adaptadores de red ({e})."))?;
    let mut out = vec![];
    for dev in list.flatten().filter_map(|e| e.file_name().into_string().ok()) {
        let base = format!("/sys/class/net/{dev}");
        let arp = sys(&dev, "type").parse().unwrap_or(0);
        // 772 es loopback. En /sys/class/net también hay archivos que no son interfaces, como bonding_masters.
        let Ok(index) = sys(&dev, "ifindex").parse::<u32>() else { continue };
        if arp == 772 {
            continue;
        }
        let event = sys(&dev, "uevent");
        let driver = fs::read_link(format!("{base}/device/driver")).ok().and_then(|p| Some(p.file_name()?.to_str()?.to_string())).unwrap_or_default();
        let kind = classify(&Facts {
            dev: &dev,
            devtype: event.lines().find_map(|l| l.strip_prefix("DEVTYPE=")).unwrap_or_default(),
            driver: &driver,
            arp,
            wireless: Path::new(&format!("{base}/phy80211")).exists(),
            hardware: Path::new(&format!("{base}/device")).exists(),
        });
        let flags = u32::from_str_radix(sys(&dev, "flags").trim_start_matches("0x"), 16).unwrap_or(0);
        // Los túneles no informan de si hay enlace: basta con que estén activados.
        let up = match sys(&dev, "operstate").as_str() {
            "up" => true,
            "unknown" => flags & 1 != 0,
            _ => false,
        };
        let internet = routes.contains_key(&dev);
        let mut dns = per_link.get(&dev).cloned().unwrap_or_default();
        if dns.is_empty() && internet && kind != Kind::Vpn {
            dns = global.clone();
        }
        out.push(Adapter {
            index,
            name: String::new(),
            desc: match kind {
                Kind::Vpn if dev.starts_with("tailscale") => "Tailscale".into(),
                Kind::Vpn if event.contains("DEVTYPE=wireguard") => "WireGuard".into(),
                Kind::Vpn => "Túnel VPN".into(),
                _ => model(index),
            },
            kind,
            up,
            ipv4: ips.get(&dev).copied(),
            gateway: routes.get(&dev).copied().flatten(),
            dns,
            internet,
            id: dev,
        });
    }
    out.sort_by_key(|a| a.index);
    label(&mut out);
    Ok(out)
}

/// Nombres legibles. El de la interfaz solo aparece si hace falta para distinguir dos iguales, o en una VPN.
fn label(list: &mut [Adapter]) {
    let kinds: Vec<Kind> = list.iter().map(|a| a.kind).collect();
    for a in list {
        let base = match a.kind {
            Kind::Wifi => "Wi-Fi",
            Kind::Ethernet => "Ethernet",
            Kind::Mobile => "Red móvil",
            Kind::Bluetooth => "Bluetooth",
            Kind::Vpn | Kind::Virtual | Kind::Hotspot => "",
        };
        a.name = match base {
            "" => a.id.clone(),
            b if kinds.iter().filter(|k| **k == a.kind).count() > 1 => format!("{b} ({})", a.id),
            b => b.into(),
        };
        if a.desc.is_empty() {
            a.desc = a.id.clone();
        }
    }
}

/// Aquí el punto de acceso es de la propia app: no hay otro que estorbe.
pub fn wifi_direct_in_use(_: &[Adapter]) -> bool {
    false
}

/// Interfaz por la que esta PC sale a internet ahora mismo, con las reglas de cualquier VPN aplicadas.
pub fn egress_index() -> Option<u32> {
    let r = json(&["route", "get", "8.8.8.8"]);
    sys(r.first()?["dev"].as_str()?, "ifindex").parse().ok()
}

/// Avisa en cuanto cambia una ruta, por ejemplo al caer una VPN. Vive mientras exista el proceso.
pub fn watch_routes(tx: std::sync::mpsc::SyncSender<()>) {
    // RTMGRP_LINK, RTMGRP_IPV4_ROUTE y RTMGRP_IPV4_RULE
    const GROUPS: u32 = 0x1 | 0x40 | 0x80;
    std::thread::spawn(move || unsafe {
        let s = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_ROUTE);
        let mut a: libc::sockaddr_nl = std::mem::zeroed();
        a.nl_family = libc::AF_NETLINK as u16;
        a.nl_groups = GROUPS;
        if s < 0 || libc::bind(s, &a as *const _ as _, std::mem::size_of_val(&a) as u32) != 0 {
            return;
        }
        let mut b = [0u8; 16384];
        loop {
            let n = libc::recv(s, b.as_mut_ptr() as _, b.len(), 0);
            // ENOBUFS: se perdieron avisos, que es otra forma de decir que algo cambió.
            if n <= 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::ENOBUFS) {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            let _ = tx.try_send(());
        }
    });
}

pub fn name(index: u32) -> Option<String> {
    let mut b = [0 as libc::c_char; libc::IF_NAMESIZE];
    unsafe {
        let p = libc::if_indextoname(index, b.as_mut_ptr());
        (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned())
    }
}

fn dev(index: u32) -> Res<String> {
    name(index).ok_or_else(|| "El adaptador de red ya no está.".into())
}

/// Activa o desactiva el reenvío y devuelve el valor anterior.
pub fn set_forwarding(index: u32, on: bool) -> Res<bool> {
    let p = format!("/proc/sys/net/ipv4/conf/{}/forwarding", dev(index)?);
    let old = text(&p) == "1";
    if old != on {
        fs::write(&p, if on { "1" } else { "0" }).map_err(|e| format!("Reenvío de paquetes: {e}"))?;
    }
    Ok(old)
}

/// Marca de las rutas que añade esta app, para no confundirlas con las del sistema.
const PROTO: &str = "137";

/// Da prioridad a una red con una ruta propia; `None` la quita. No toca las que ya había.
pub fn set_metric(index: u32, metric: Option<u32>) -> Res<Option<u32>> {
    let d = dev(index)?;
    let _ = run("ip", &["-4", "route", "flush", "table", "main", "dev", &d, "proto", PROTO]);
    let Some(m) = metric else { return Ok(None) };
    let via = default_routes(&json(&["route", "show", "table", "main"])).get(&d).copied().flatten().map(|g| g.to_string());
    let m = m.to_string();
    let mut args = vec!["-4", "route", "replace", "default"];
    if let Some(v) = &via {
        args.extend(["via", v]);
    }
    args.extend(["dev", &d, "proto", PROTO, "metric", &m]);
    run("ip", &args).map_err(|e| format!("Prioridad de red: {e}"))?;
    Ok(None)
}

pub fn add_ip(index: u32, ip: Ipv4Addr) -> Res<()> {
    let d = dev(index)?;
    run("ip", &["link", "set", &d, "up"])
        .and_then(|_| run("ip", &["-4", "addr", "replace", &format!("{ip}/24"), "brd", "+", "dev", &d]))
        .map(drop)
        .map_err(|e| format!("No se pudo asignar {ip} al adaptador: {e}"))
}

pub fn remove_ip(index: u32, ip: Ipv4Addr) {
    if let Ok(d) = dev(index) {
        let _ = run("ip", &["-4", "addr", "del", &format!("{ip}/24"), "dev", &d]);
    }
}

/// Bytes (recibidos, enviados) por la interfaz.
pub fn counters(index: u32) -> (u64, u64) {
    let Ok(d) = dev(index) else { return (0, 0) };
    let f = |k: &str| sys(&d, &format!("statistics/{k}")).parse().unwrap_or(0);
    (f("rx_bytes"), f("tx_bytes"))
}

/// Dirección física del adaptador.
pub fn mac(index: u32) -> Vec<u8> {
    dev(index).map(|d| parse_mac(&sys(&d, "address")).to_vec()).unwrap_or_default()
}

pub fn fmt_mac(m: &[u8]) -> String {
    m.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

pub fn parse_mac(s: &str) -> [u8; 6] {
    let mut m = [0; 6];
    for (b, h) in m.iter_mut().zip(s.split(':')) {
        *b = u8::from_str_radix(h, 16).unwrap_or(0);
    }
    m
}

pub struct Neighbor {
    pub ip: Ipv4Addr,
    pub mac: String,
    /// Contestó hace poco.
    pub reachable: bool,
    /// La fijó esta app: no caduca, así que no dice si el dispositivo sigue aquí.
    pub permanent: bool,
}

fn neighbor(v: &Value) -> Option<Neighbor> {
    let mac = v["lladdr"].as_str()?.to_ascii_uppercase();
    let is = |s: &str| v["state"].as_array().is_some_and(|l| l.iter().any(|x| x == s));
    Some(Neighbor { ip: ip_of(v, "dst")?, reachable: is("REACHABLE"), permanent: is("PERMANENT"), mac })
}

/// Tabla ARP de una interfaz.
pub fn neighbors(index: u32) -> Vec<Neighbor> {
    dev(index).map(|d| json(&["neigh", "show", "dev", &d]).iter().filter_map(neighbor).collect()).unwrap_or_default()
}

/// Fija la dirección física de un dispositivo: un teléfono en reposo puede no contestar a ARP.
pub fn pin(index: u32, ip: Ipv4Addr, mac: [u8; 6]) -> Res<()> {
    for n in neighbors(index).iter().filter(|n| n.permanent && n.ip != ip && parse_mac(&n.mac) == mac) {
        unpin(index, n.ip);
    }
    let (d, ip) = (dev(index)?, ip.to_string());
    run("ip", &["neigh", "replace", &ip, "lladdr", &fmt_mac(&mac), "dev", &d, "nud", "permanent"])
        .map(drop)
        .map_err(|e| format!("No se pudo fijar {ip}: {e}"))
}

pub fn unpin(index: u32, ip: Ipv4Addr) {
    if let Ok(d) = dev(index) {
        let _ = run("ip", &["neigh", "del", &ip.to_string(), "dev", &d]);
    }
}

/// Envía un byte a cada dispositivo para que el sistema compruebe por sí mismo si sigue ahí.
/// El resultado se lee después en `neighbors`.
pub fn poke(src: Ipv4Addr, to: impl Iterator<Item = Ipv4Addr>) {
    let Ok(s) = std::net::UdpSocket::bind((src, 0)) else { return };
    // Puerto 9: descartar.
    to.for_each(|ip| drop(s.send_to(&[0], (ip, 9))));
}

/// Pregunta por ARP si alguien responde en `ip`. Olvida lo que se sabía de esa dirección.
pub fn arp_alive(ip: Ipv4Addr, src: Ipv4Addr) -> bool {
    let Some(a) = adapters().ok().and_then(|l| l.into_iter().find(|a| a.ipv4 == Some(src))) else { return false };
    unpin(a.index, ip);
    poke(src, [ip].into_iter());
    std::thread::sleep(std::time::Duration::from_millis(1200));
    neighbors(a.index).iter().any(|n| n.ip == ip && n.reachable)
}

/// Obliga a un socket a salir por una interfaz aunque la tabla de rutas prefiera otra.
pub fn bind_to(s: &impl AsRawFd, index: u32) -> std::io::Result<()> {
    let d = name(index).ok_or(std::io::ErrorKind::NotFound)?;
    let r = unsafe { libc::setsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_BINDTODEVICE, d.as_ptr() as _, d.len() as u32) };
    if r == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn kind(dev: &str, devtype: &str, driver: &str, arp: u32, wireless: bool, hardware: bool) -> Kind {
        classify(&Facts { dev, devtype, driver, arp, wireless, hardware })
    }
    #[test]
    fn clasifica_adaptadores() {
        assert_eq!(kind("wlp2s0", "wlan", "rtw89_8852be", 1, true, true), Kind::Wifi);
        assert_eq!(kind(AP, "wlan", "rtw89_8852be", 1, true, true), Kind::Hotspot);
        assert_eq!(kind("casa", "wireguard", "", 65534, false, false), Kind::Vpn);
        assert_eq!(kind("tun0", "", "", 65534, false, false), Kind::Vpn);
        assert_eq!(kind("enp3s0", "", "r8169", 1, false, true), Kind::Ethernet);
        assert_eq!(kind("usb0", "", "rndis_host", 1, false, true), Kind::Mobile);
        assert_eq!(kind("docker0", "bridge", "", 1, false, false), Kind::Virtual);
        assert_eq!(kind("veth12", "", "", 1, false, false), Kind::Virtual);
    }
    #[test]
    fn encuentra_las_rutas_a_internet() {
        let v: Vec<Value> = serde_json::from_str(
            r#"[{"dst":"default","dev":"casa","table":"51820","scope":"link"},
                {"dst":"default","gateway":"192.168.1.1","dev":"wlan0","protocol":"dhcp","metric":600},
                {"dst":"0.0.0.0/1","gateway":"10.8.0.1","dev":"tun0"},{"dst":"128.0.0.0/1","gateway":"10.8.0.1","dev":"tun0"},
                {"dst":"0.0.0.0/1","dev":"medio"},{"type":"unreachable","dst":"default","dev":"lo"},
                {"dst":"10.0.0.0/8","dev":"eth0"}]"#,
        )
        .unwrap();
        let r = default_routes(&v);
        assert_eq!(r.len(), 3);
        assert_eq!(r["casa"], None);
        assert_eq!(r["wlan0"], Some(Ipv4Addr::new(192, 168, 1, 1)));
        assert_eq!(r["tun0"], Some(Ipv4Addr::new(10, 8, 0, 1)));
    }
    #[test]
    fn lee_los_dns() {
        let t = "Global:\nLink 2 (eth0):\nLink 3 (wlan0): 192.168.1.1 fe80::1%3\nLink 9 (casa): 10.8.0.1#dns.casa\n";
        let m = link_dns(t);
        assert_eq!(m["wlan0"], [Ipv4Addr::new(192, 168, 1, 1)]);
        assert_eq!(m["casa"], [Ipv4Addr::new(10, 8, 0, 1)]);
        assert!(m["eth0"].is_empty());
        assert_eq!(conf_dns("# x\nnameserver 127.0.0.53\nnameserver 9.9.9.9\n"), [Ipv4Addr::new(9, 9, 9, 9)]);
    }
    #[test]
    fn lee_vecinos() {
        let v: Value = serde_json::from_str(r#"{"dst":"192.168.137.10","lladdr":"3a:11:22:33:44:55","state":["PERMANENT"]}"#).unwrap();
        let n = neighbor(&v).unwrap();
        assert!(n.permanent && !n.reachable && n.mac == "3A:11:22:33:44:55");
        assert!(neighbor(&serde_json::json!({"dst":"192.168.137.11","state":["FAILED"]})).is_none());
    }
    #[test]
    fn lee_la_red_real() {
        let a = adapters().unwrap();
        if let Some(i) = egress_index() {
            assert!(a.iter().find(|a| a.index == i).unwrap().internet);
        }
    }
}
