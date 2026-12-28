//! Servidor DHCP mínimo para el hotspot. En modo pasivo solo aprende los nombres de los dispositivos.
use crate::{
    lock,
    net::{self, fmt_mac},
    Res,
};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    collections::{HashMap, HashSet},
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const LEASE: u32 = 12 * 3600;
const MAGIC: [u8; 4] = [99, 130, 83, 99];

#[derive(Default)]
pub struct Shared {
    pub fixed: Mutex<HashMap<String, Ipv4Addr>>,
    pub names: Mutex<HashMap<String, String>>,
    /// Avisa de que un dispositivo acaba de recibir dirección.
    pub leased: Mutex<Option<std::sync::mpsc::SyncSender<()>>>,
}

pub struct Settings {
    pub gateway: Ipv4Addr,
    pub mtu: Option<u16>,
    pub metered: bool,
    pub passive: bool,
    /// Interfaz por la que se reparte.
    pub index: u32,
    /// Interfaz en la que se fija la dirección física de cada dispositivo.
    pub pin: Option<u32>,
}

struct Request {
    kind: u8,
    mac: String,
    wanted: Option<Ipv4Addr>,
    server: Option<Ipv4Addr>,
    host: Option<String>,
}

fn parse(p: &[u8]) -> Option<Request> {
    if p.len() < 241 || p[0] != 1 || p[2] != 6 || p[236..240] != MAGIC {
        return None;
    }
    let mut r = Request { kind: 0, mac: fmt_mac(&p[28..34]), wanted: None, server: None, host: None };
    let ip = |v: &[u8]| <[u8; 4]>::try_from(v).ok().map(Ipv4Addr::from);
    let mut i = 240;
    while i < p.len() && p[i] != 255 {
        if p[i] == 0 {
            i += 1;
            continue;
        }
        let len = *p.get(i + 1)? as usize;
        let v = p.get(i + 2..i + 2 + len)?;
        match p[i] {
            53 => r.kind = *v.first()?,
            50 => r.wanted = ip(v),
            54 => r.server = ip(v),
            12 => {
                let h: String = String::from_utf8_lossy(v).chars().filter(|c| !c.is_control()).take(63).collect();
                r.host = (!h.is_empty()).then_some(h);
            }
            _ => {}
        }
        i += 2 + len;
    }
    let ciaddr = Ipv4Addr::new(p[12], p[13], p[14], p[15]);
    if r.wanted.is_none() && !ciaddr.is_unspecified() {
        r.wanted = Some(ciaddr);
    }
    (r.kind != 0).then_some(r)
}

struct Pool {
    gateway: Ipv4Addr,
    leases: HashMap<String, (Ipv4Addr, Instant)>,
}

impl Pool {
    fn pick(&mut self, mac: &str, wanted: Option<Ipv4Addr>, fixed: &HashMap<String, Ipv4Addr>) -> Option<Ipv4Addr> {
        let now = Instant::now();
        self.leases.retain(|_, (_, t)| *t > now);
        // Si otro la está usando, se da una provisional hasta que la deje.
        if let Some(ip) = fixed.get(mac).filter(|ip| !self.leases.iter().any(|(m, (l, _))| m != mac && l == *ip)) {
            return Some(*ip);
        }
        let g = self.gateway.octets();
        let free = |ip: Ipv4Addr| {
            let o = ip.octets();
            o[..3] == g[..3]
                && (10..=250).contains(&o[3])
                && !fixed.values().any(|f| *f == ip)
                && !self.leases.iter().any(|(m, (l, _))| m != mac && *l == ip)
        };
        let previous = self.leases.get(mac).map(|l| l.0);
        previous
            .into_iter()
            .chain(wanted)
            .chain((10..=250).map(|n| Ipv4Addr::new(g[0], g[1], g[2], n)))
            .find(|ip| free(*ip))
    }
}

/// Respuesta a un paquete, o `None` si no hay que contestar.
fn answer(p: &[u8], r: &Request, pool: &mut Pool, s: &Settings, fixed: &HashMap<String, Ipv4Addr>) -> Option<Vec<u8>> {
    if r.server.is_some_and(|x| x != s.gateway) {
        return None;
    }
    let (kind, ip) = match r.kind {
        1 => (2, pool.pick(&r.mac, r.wanted, fixed)?),
        3 => {
            let ip = pool.pick(&r.mac, r.wanted, fixed)?;
            if r.wanted.is_some_and(|w| w != ip) {
                (6, Ipv4Addr::UNSPECIFIED)
            } else {
                (5, ip)
            }
        }
        7 => {
            pool.leases.remove(&r.mac);
            return None;
        }
        _ => return None,
    };
    if kind != 6 {
        let hold = if kind == 2 { 60 } else { LEASE as u64 };
        pool.leases.insert(r.mac.clone(), (ip, Instant::now() + Duration::from_secs(hold)));
    }
    let mut o = vec![0u8; 240];
    o[0] = 2;
    o[1] = 1;
    o[2] = 6;
    o[4..8].copy_from_slice(&p[4..8]);
    o[10..12].copy_from_slice(&p[10..12]);
    o[16..20].copy_from_slice(&ip.octets());
    o[28..44].copy_from_slice(&p[28..44]);
    o[236..240].copy_from_slice(&MAGIC);
    let g = s.gateway.octets();
    let mut opt = |c: u8, v: &[u8]| {
        o.push(c);
        o.push(v.len() as u8);
        o.extend_from_slice(v);
    };
    opt(53, &[kind]);
    opt(54, &g);
    if kind != 6 {
        opt(51, &LEASE.to_be_bytes());
        opt(1, &[255, 255, 255, 0]);
        opt(3, &g);
        opt(6, &g);
        opt(28, &[g[0], g[1], g[2], 255]);
        if let Some(m) = s.mtu {
            opt(26, &m.to_be_bytes());
        }
        if s.metered {
            // Android trata la red como de datos limitados al recibir esta marca.
            opt(43, b"ANDROID_METERED");
        }
    }
    o.push(255);
    o.resize(o.len().max(300), 0);
    Some(o)
}

pub struct Dhcp {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Dhcp {
    pub fn start(s: Settings, shared: Arc<Shared>) -> Res<Dhcp> {
        // En modo pasivo escucha en todas las direcciones para no quitarle mensajes directos a Windows.
        // En Linux, un socket con dirección propia no recibe los mensajes de difusión: se ata a la interfaz.
        let bind = if s.passive || cfg!(target_os = "linux") { Ipv4Addr::UNSPECIFIED } else { s.gateway };
        let open = || -> std::io::Result<UdpSocket> {
            let k = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
            k.set_reuse_address(true)?;
            k.set_broadcast(true)?;
            k.set_read_timeout(Some(Duration::from_millis(500)))?;
            #[cfg(target_os = "linux")]
            net::bind_to(&k, s.index)?;
            k.bind(&SocketAddrV4::new(bind, 67).into())?;
            Ok(k.into())
        };
        let sock = open().map_err(|e| format!("No se pudo iniciar el reparto de direcciones (DHCP): {e}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut pool = Pool { gateway: s.gateway, leases: HashMap::new() };
            let mut buf = [0u8; 1500];
            let mut pinned = HashSet::new();
            while !flag.load(Ordering::Relaxed) {
                let Ok((n, _)) = sock.recv_from(&mut buf) else { continue };
                let Some(r) = parse(&buf[..n]) else { continue };
                if let Some(h) = &r.host {
                    lock(&shared.names).insert(r.mac.clone(), h.clone());
                }
                if s.passive {
                    continue;
                }
                let fixed = lock(&shared.fixed).clone();
                if let Some(o) = answer(&buf[..n], &r, &mut pool, &s, &fixed) {
                    // Confirmada (5): se fija antes de avisar, para que no se pierda ni la primera respuesta.
                    if let Some(i) = s.pin.filter(|_| o[242] == 5) {
                        let ip = Ipv4Addr::new(o[16], o[17], o[18], o[19]);
                        if net::pin(i, ip, net::parse_mac(&r.mac)).is_ok() {
                            pinned.insert(ip);
                        }
                        if let Some(tx) = &*lock(&shared.leased) {
                            let _ = tx.try_send(());
                        }
                    }
                    let _ = sock.send_to(&o, SocketAddrV4::new(Ipv4Addr::BROADCAST, 68));
                }
            }
            if let Some(i) = s.pin {
                pinned.into_iter().for_each(|ip| net::unpin(i, ip));
            }
        });
        Ok(Dhcp { stop, thread: Some(thread) })
    }
}

impl Drop for Dhcp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: Ipv4Addr = Ipv4Addr::new(192, 168, 50, 1);
    fn packet(kind: u8, mac: u8, extra: &[u8]) -> Vec<u8> {
        let mut p = vec![0u8; 240];
        p[0] = 1;
        p[1] = 1;
        p[2] = 6;
        p[4..8].copy_from_slice(&[1, 2, 3, 4]);
        p[33] = mac;
        p[236..240].copy_from_slice(&MAGIC);
        p.extend_from_slice(&[53, 1, kind]);
        p.extend_from_slice(extra);
        p.push(255);
        p
    }
    fn ask(pool: &mut Pool, p: &[u8], fixed: &HashMap<String, Ipv4Addr>) -> Option<Vec<u8>> {
        let s = Settings { gateway: G, mtu: Some(1420), metered: true, passive: false, index: 0, pin: None };
        answer(p, &parse(p).unwrap(), pool, &s, fixed)
    }
    fn ip(o: &[u8]) -> Ipv4Addr {
        Ipv4Addr::new(o[16], o[17], o[18], o[19])
    }
    #[test]
    fn asigna_y_confirma() {
        let mut pool = Pool { gateway: G, leases: HashMap::new() };
        let f = HashMap::new();
        let a = ask(&mut pool, &packet(1, 1, &[12, 3, b'm', b'o', b'v']), &f).unwrap();
        let b = ask(&mut pool, &packet(1, 2, &[]), &f).unwrap();
        assert_eq!((a[242], ip(&a)), (2, Ipv4Addr::new(192, 168, 50, 10)));
        assert_ne!(ip(&a), ip(&b));
        assert_eq!(a[4..8], [1, 2, 3, 4]);
        // Sin router (3) o sin DNS (6), el móvil se conecta pero no navega.
        for c in [3, 6] {
            assert!(a[240..].windows(6).any(|w| w == [c, 4, 192, 168, 50, 1]), "falta la opción {c}");
        }
        let ack = ask(&mut pool, &packet(3, 1, &[50, 4, 192, 168, 50, 10]), &f).unwrap();
        assert_eq!((ack[242], ip(&ack)), (5, ip(&a)));
        assert!(ack.windows(15).any(|w| w == b"ANDROID_METERED"));
        assert_eq!(parse(&packet(1, 1, &[12, 3, b'm', b'o', b'v'])).unwrap().host.unwrap(), "mov");
    }
    #[test]
    fn ip_fija_y_rechazo() {
        let mut pool = Pool { gateway: G, leases: HashMap::new() };
        let f = HashMap::from([("00:00:00:00:00:07".to_string(), Ipv4Addr::new(192, 168, 50, 77))]);
        assert_eq!(ip(&ask(&mut pool, &packet(1, 7, &[]), &f).unwrap()).octets()[3], 77);
        // Pide una IP de otra red: se rechaza para que empiece de nuevo.
        assert_eq!(ask(&mut pool, &packet(3, 7, &[50, 4, 10, 0, 0, 5]), &f).unwrap()[242], 6);
        // El mensaje va dirigido a otro servidor.
        assert!(ask(&mut pool, &packet(3, 7, &[54, 4, 10, 0, 0, 1]), &f).is_none());
    }
    #[test]
    fn ip_fija_ocupada_espera() {
        let mut pool = Pool { gateway: G, leases: HashMap::new() };
        let taken = ip(&ask(&mut pool, &packet(1, 1, &[]), &HashMap::new()).unwrap());
        let f = HashMap::from([("00:00:00:00:00:07".to_string(), taken)]);
        assert_ne!(ip(&ask(&mut pool, &packet(1, 7, &[]), &f).unwrap()), taken);
        pool.leases.remove("00:00:00:00:00:01");
        assert_eq!(ip(&ask(&mut pool, &packet(1, 7, &[]), &f).unwrap()), taken);
    }
    #[test]
    fn muchos_dispositivos_reciben_direccion_y_dns() {
        let mut pool = Pool { gateway: G, leases: HashMap::new() };
        let f = HashMap::new();
        let mut used = std::collections::HashSet::new();
        for mac in 1..=100 {
            let offer = ip(&ask(&mut pool, &packet(1, mac, &[]), &f).unwrap());
            let ack = ask(&mut pool, &packet(3, mac, &[&[50, 4][..], &offer.octets()].concat()), &f).unwrap();
            assert_eq!((ack[242], ip(&ack)), (5, offer));
            assert!(ack[240..].windows(6).any(|w| w == [6, 4, 192, 168, 50, 1]));
            assert!(used.insert(offer), "{offer} repetida");
        }
    }
    #[test]
    fn soporta_basura() {
        assert!(parse(&[1; 10]).is_none());
        let mut p = packet(1, 1, &[]);
        p.pop();
        p.extend_from_slice(&[12, 200, 1]);
        assert!(parse(&p).is_none());
    }
}
