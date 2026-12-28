//! Consulta de adaptadores, rutas y vecinos con la IP Helper API.
use crate::Res;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, net::Ipv4Addr};
use windows::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, WIN32_ERROR},
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Networking::WinSock::*,
};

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
    pub id: String,
    pub index: u32,
    pub name: String,
    pub desc: String,
    pub kind: Kind,
    pub up: bool,
    pub ipv4: Option<Ipv4Addr>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    /// Tiene ruta a todo internet (0.0.0.0/0, o el par /1 que usa WireGuard).
    pub internet: bool,
}

pub fn classify(desc: &str, if_type: u32) -> Kind {
    let d = desc.to_lowercase();
    let has = |l: &[&str]| l.iter().any(|x| d.contains(x));
    if has(&["wi-fi direct virtual", "hosted network virtual"]) {
        Kind::Hotspot
    } else if has(&["wireguard", "wintun", "tap-", "openvpn", "tailscale", "vpn", "tunnel", "speedify", "nordlynx", "zerotier"])
        || matches!(if_type, 23 | 131)
    {
        Kind::Vpn
    } else if has(&["hyper-v", "virtualbox", "vmware", "loopback"]) || if_type == 24 {
        Kind::Virtual
    } else if has(&["bluetooth"]) {
        Kind::Bluetooth
    } else if matches!(if_type, 243 | 244) || has(&["remote ndis", "apple mobile", "mobile broadband"]) {
        Kind::Mobile
    } else if if_type == 71 {
        Kind::Wifi
    } else if if_type == 6 {
        Kind::Ethernet
    } else {
        Kind::Virtual
    }
}

unsafe fn sockaddr_v4(p: *const SOCKADDR) -> Option<Ipv4Addr> {
    if p.is_null() || (*p).sa_family != AF_INET {
        return None;
    }
    let s = &*(p as *const SOCKADDR_IN);
    Some(Ipv4Addr::from(s.sin_addr.S_un.S_addr.to_ne_bytes()))
}

pub fn inet(ip: Ipv4Addr) -> SOCKADDR_INET {
    let mut s = SOCKADDR_INET::default();
    s.Ipv4.sin_family = AF_INET;
    s.Ipv4.sin_addr.S_un.S_addr = u32::from_ne_bytes(ip.octets());
    s
}

/// Índices de interfaz con ruta completa a internet.
fn default_routes() -> Vec<u32> {
    let mut bits: HashMap<u32, u8> = HashMap::new();
    unsafe {
        let mut t = std::ptr::null_mut();
        if GetIpForwardTable2(AF_INET, &mut t).is_err() {
            return vec![];
        }
        for r in std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize) {
            let dst = Ipv4Addr::from(r.DestinationPrefix.Prefix.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()).octets()[0];
            let b = match (r.DestinationPrefix.PrefixLength, dst) {
                (0, _) => 3,
                (1, 0) => 1,
                (1, 128) => 2,
                _ => 0,
            };
            *bits.entry(r.InterfaceIndex).or_default() |= b;
        }
        FreeMibTable(t as _);
    }
    bits.into_iter().filter(|(_, b)| *b == 3).map(|(i, _)| i).collect()
}

/// Ya hay un punto de acceso Wi-Fi Direct encendido, de esta app o de otra.
pub fn wifi_direct_in_use(all: &[Adapter]) -> bool {
    all.iter().any(|a| a.kind == Kind::Hotspot && a.up)
}

pub fn adapters() -> Res<Vec<Adapter>> {
    let routes = default_routes();
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size = 32 * 1024u32;
    let mut out = vec![];
    unsafe {
        let mut buf: Vec<u64>;
        loop {
            buf = vec![0; size as usize / 8 + 1];
            let r = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr() as _), &mut size);
            match WIN32_ERROR(r) {
                WIN32_ERROR(0) => break,
                ERROR_BUFFER_OVERFLOW => continue,
                e => return Err(format!("No se pudieron leer los adaptadores de red ({}).", e.0)),
            }
        }
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !p.is_null() {
            let a = &*p;
            let index = a.Anonymous1.Anonymous.IfIndex;
            let desc = a.Description.to_string().unwrap_or_default();
            let mut ipv4 = None;
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                if let Some(ip) = sockaddr_v4((*u).Address.lpSockaddr) {
                    // Una dirección real tiene prioridad sobre la automática 169.254.x.x.
                    if ipv4.is_none_or(|x: Ipv4Addr| x.is_link_local()) {
                        ipv4 = Some(ip);
                    }
                }
                u = (*u).Next;
            }
            let mut dns = vec![];
            let mut d = a.FirstDnsServerAddress;
            while !d.is_null() {
                dns.extend(sockaddr_v4((*d).Address.lpSockaddr));
                d = (*d).Next;
            }
            let gateway = if a.FirstGatewayAddress.is_null() {
                None
            } else {
                sockaddr_v4((*a.FirstGatewayAddress).Address.lpSockaddr)
            };
            out.push(Adapter {
                id: a.AdapterName.to_string().unwrap_or_default(),
                index,
                name: a.FriendlyName.to_string().unwrap_or_default(),
                kind: classify(&desc, a.IfType),
                desc,
                up: a.OperStatus == IfOperStatusUp,
                ipv4,
                gateway,
                dns,
                internet: routes.contains(&index),
            });
            p = a.Next;
        }
    }
    Ok(out)
}

/// Interfaz por la que esta PC sale a internet ahora mismo.
pub fn egress_index() -> Option<u32> {
    let dst = inet(Ipv4Addr::new(8, 8, 8, 8));
    let mut idx = 0;
    let r = unsafe { GetBestInterfaceEx(&dst as *const _ as *const SOCKADDR, &mut idx) };
    (r == 0 && idx != 0).then_some(idx)
}

/// Avisa en cuanto cambia una ruta, por ejemplo al caer una VPN. Vive mientras exista el proceso.
pub fn watch_routes(tx: std::sync::mpsc::SyncSender<()>) {
    unsafe extern "system" fn changed(ctx: *const std::ffi::c_void, _: *const MIB_IPFORWARD_ROW2, _: MIB_NOTIFICATION_TYPE) {
        let _ = (*(ctx as *const std::sync::mpsc::SyncSender<()>)).try_send(());
    }
    let mut h = windows::Win32::Foundation::HANDLE::default();
    let ctx = Box::into_raw(Box::new(tx));
    unsafe {
        let _ = NotifyRouteChange2(AF_INET, Some(changed), ctx as _, false, &mut h);
    }
}

fn ip_interface(index: u32) -> Res<MIB_IPINTERFACE_ROW> {
    let mut row = MIB_IPINTERFACE_ROW::default();
    unsafe { InitializeIpInterfaceEntry(&mut row) };
    row.Family = AF_INET;
    row.InterfaceIndex = index;
    unsafe { GetIpInterfaceEntry(&mut row) }.ok().map_err(|e| e.message())?;
    // Windows rechaza la escritura en IPv4 si este campo no es cero.
    row.SitePrefixLength = 0;
    Ok(row)
}

/// Activa o desactiva el reenvío y devuelve el valor anterior.
pub fn set_forwarding(index: u32, on: bool) -> Res<bool> {
    let mut row = ip_interface(index)?;
    let old = row.ForwardingEnabled;
    if old != on {
        row.ForwardingEnabled = on;
        unsafe { SetIpInterfaceEntry(&mut row) }.ok().map_err(|e| format!("Reenvío de paquetes: {}", e.message()))?;
    }
    Ok(old)
}

/// Cambia la prioridad de la interfaz. `None` significa métrica automática. Devuelve el valor anterior.
pub fn set_metric(index: u32, metric: Option<u32>) -> Res<Option<u32>> {
    let mut row = ip_interface(index)?;
    let old = (!row.UseAutomaticMetric).then_some(row.Metric);
    row.UseAutomaticMetric = metric.is_none();
    if let Some(m) = metric {
        row.Metric = m;
    }
    unsafe { SetIpInterfaceEntry(&mut row) }.ok().map_err(|e| format!("Prioridad de red: {}", e.message()))?;
    Ok(old)
}

fn unicast(index: u32, ip: Ipv4Addr) -> MIB_UNICASTIPADDRESS_ROW {
    let mut row = MIB_UNICASTIPADDRESS_ROW::default();
    unsafe { InitializeUnicastIpAddressEntry(&mut row) };
    row.InterfaceIndex = index;
    row.Address = inet(ip);
    row.OnLinkPrefixLength = 24;
    row.DadState = IpDadStatePreferred;
    row
}

pub fn add_ip(index: u32, ip: Ipv4Addr) -> Res<()> {
    unsafe { CreateUnicastIpAddressEntry(&unicast(index, ip)) }
        .ok()
        .map_err(|e| format!("No se pudo asignar {ip} al adaptador: {}", e.message()))
}

pub fn remove_ip(index: u32, ip: Ipv4Addr) {
    let _ = unsafe { DeleteUnicastIpAddressEntry(&unicast(index, ip)) };
}

/// Bytes (recibidos, enviados) por la interfaz.
pub fn counters(index: u32) -> (u64, u64) {
    let mut row = MIB_IF_ROW2 { InterfaceIndex: index, ..Default::default() };
    if unsafe { GetIfEntry2(&mut row) }.is_ok() {
        (row.InOctets, row.OutOctets)
    } else {
        (0, 0)
    }
}

/// Dirección física del adaptador.
pub fn mac(index: u32) -> Vec<u8> {
    let mut row = MIB_IF_ROW2 { InterfaceIndex: index, ..Default::default() };
    if unsafe { GetIfEntry2(&mut row) }.is_ok() {
        row.PhysicalAddress[..(row.PhysicalAddressLength as usize).min(32)].to_vec()
    } else {
        vec![]
    }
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
    /// La fijó Windows: no caduca, así que no dice si el dispositivo sigue aquí.
    pub permanent: bool,
}

/// Tabla ARP de una interfaz, sin difusión ni multidifusión.
pub fn neighbors(index: u32) -> Vec<Neighbor> {
    let mut out = vec![];
    unsafe {
        let mut t = std::ptr::null_mut();
        if GetIpNetTable2(AF_INET, &mut t).is_err() {
            return out;
        }
        for r in std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize) {
            let mac = &r.PhysicalAddress[..6];
            if r.InterfaceIndex != index || r.PhysicalAddressLength != 6 || mac[0] & 1 == 1 || mac == [0; 6] {
                continue;
            }
            out.push(Neighbor {
                ip: Ipv4Addr::from(r.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()),
                mac: fmt_mac(mac),
                reachable: r.State == NlnsReachable,
                permanent: r.State == NlnsPermanent,
            });
        }
        FreeMibTable(t as _);
    }
    out
}

/// Fija la dirección física de un dispositivo, como hace el DHCP de Windows con los suyos.
/// Un teléfono en reposo puede no contestar a ARP: sin esto, Windows tira todo lo que le llega de internet.
pub fn pin(index: u32, ip: Ipv4Addr, mac: [u8; 6]) -> Res<()> {
    // Quien cambia de dirección deja libre la anterior.
    for n in neighbors(index).iter().filter(|n| n.permanent && n.ip != ip && parse_mac(&n.mac) == mac) {
        unpin(index, n.ip);
    }
    unpin(index, ip);
    let mut row = MIB_IPNET_ROW2 { InterfaceIndex: index, Address: inet(ip), PhysicalAddressLength: 6, State: NlnsPermanent, ..Default::default() };
    row.PhysicalAddress[..6].copy_from_slice(&mac);
    unsafe { CreateIpNetEntry2(&row) }.ok().map_err(|e| format!("No se pudo fijar {ip}: {}", e.message()))
}

pub fn unpin(index: u32, ip: Ipv4Addr) {
    let _ = unsafe { DeleteIpNetEntry2(&MIB_IPNET_ROW2 { InterfaceIndex: index, Address: inet(ip), ..Default::default() }) };
}

/// Envía un byte a cada dispositivo para que Windows compruebe por sí mismo si sigue ahí.
/// El resultado se lee después en `neighbors`.
pub fn poke(src: Ipv4Addr, to: impl Iterator<Item = Ipv4Addr>) {
    let Ok(s) = std::net::UdpSocket::bind((src, 0)) else { return };
    // Puerto 9: descartar.
    to.for_each(|ip| drop(s.send_to(&[0], (ip, 9))));
}

/// Pregunta por ARP si alguien responde en `ip`. Puede tardar unos segundos si no hay nadie.
/// Borra la dirección física que Windows tenía guardada: con un dispositivo en uso, corta su tráfico
/// hasta que conteste. Para saber si sigue conectado, usar `poke`.
pub fn arp_alive(ip: Ipv4Addr, src: Ipv4Addr) -> bool {
    let mut mac = [0u8; 8];
    let mut len = 6u32;
    let n = |i: Ipv4Addr| u32::from_ne_bytes(i.octets());
    unsafe { SendARP(n(ip), n(src), mac.as_mut_ptr() as _, &mut len) == 0 && len == 6 }
}

/// Obliga a un socket a salir por una interfaz aunque la tabla de rutas prefiera otra.
pub fn bind_to(s: &impl std::os::windows::io::AsRawSocket, index: u32) -> std::io::Result<()> {
    use windows::Win32::Networking::WinSock::{setsockopt, IPPROTO_IP, IP_UNICAST_IF, SOCKET};
    let r = unsafe { setsockopt(SOCKET(s.as_raw_socket() as usize), IPPROTO_IP.0, IP_UNICAST_IF, Some(&index.to_be_bytes())) };
    if r == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clasifica_adaptadores() {
        assert_eq!(classify("WireGuard Tunnel", 53), Kind::Vpn);
        assert_eq!(classify("Microsoft Wi-Fi Direct Virtual Adapter #2", 71), Kind::Hotspot);
        assert_eq!(classify("Realtek RTL8852BE WiFi 6 802.11ax PCIe Adapter", 71), Kind::Wifi);
        assert_eq!(classify("Realtek Gaming GbE Family Controller", 6), Kind::Ethernet);
        assert_eq!(classify("Hyper-V Virtual Ethernet Adapter", 6), Kind::Virtual);
        assert_eq!(classify("Remote NDIS based Internet Sharing Device", 6), Kind::Mobile);
    }
    #[test]
    fn lee_la_red_real() {
        let a = adapters().unwrap();
        assert!(!a.is_empty());
        if let Some(i) = egress_index() {
            let e = a.iter().find(|a| a.index == i).unwrap();
            println!("salida: {} {:?} internet={}", e.name, e.kind, e.internet);
            assert!(e.internet);
        }
    }
}
