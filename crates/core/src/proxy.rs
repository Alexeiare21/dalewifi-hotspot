//! Combinador: proxy SOCKS5 y HTTP que reparte conexiones entre varias redes.
//! Idea tomada de alexkirsz/dispatch. Suma velocidad entre descargas, no dentro de una sola.
use crate::{lock, Res};
use std::{
    collections::HashSet,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc, Mutex, RwLock,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{copy_bidirectional, AsyncReadExt, AsyncWriteExt},
    net::{lookup_host, TcpListener, TcpSocket, TcpStream},
    sync::Semaphore,
    task::JoinHandle,
    time::timeout,
};

/// Redes a las que solo se llega con permiso de red local.
const PRIVATE: [(Ipv4Addr, u8); 5] = [
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
];

pub struct Link {
    pub id: String,
    pub name: String,
    pub index: u32,
    pub ip: Ipv4Addr,
    pub weight: u32,
    pub bytes: AtomicU64,
    pub conns: AtomicU64,
    /// Turnos acumulados del reparto y momento hasta el que se evita tras un fallo.
    state: Mutex<(i64, Option<Instant>)>,
}

impl Link {
    pub fn new(id: String, name: String, index: u32, ip: Ipv4Addr, weight: u32) -> Link {
        let state = Mutex::new((0, None));
        Link { id, name, index, ip, weight: weight.clamp(1, 10), bytes: 0.into(), conns: 0.into(), state }
    }
    pub fn healthy(&self) -> bool {
        lock(&self.state).1.is_none_or(|t| t < Instant::now())
    }
}

/// Lo que puede hacer un dispositivo del hotspot. La propia PC no tiene límites.
#[derive(Default, Clone)]
pub struct Access {
    pub open: bool,
    pub lan: bool,
    pub blocked: HashSet<Ipv4Addr>,
}

#[derive(Default)]
pub struct Shared {
    pub links: RwLock<Vec<Arc<Link>>>,
    pub access: RwLock<Access>,
}

impl Shared {
    /// Reparto ponderado. Los enlaces con fallos recientes quedan al final, como último recurso.
    fn order(&self) -> Vec<Arc<Link>> {
        let mut v = self.links.read().unwrap().clone();
        let total: i64 = v.iter().map(|l| l.weight as i64).sum();
        v.iter().for_each(|l| lock(&l.state).0 += l.weight as i64);
        v.sort_by_key(|l| (!l.healthy(), std::cmp::Reverse(lock(&l.state).0)));
        if let Some(f) = v.first() {
            lock(&f.state).0 -= total;
        }
        v
    }

    fn allowed(&self, from: IpAddr, to: Ipv4Addr) -> bool {
        if from.is_loopback() {
            return true;
        }
        let a = self.access.read().unwrap();
        let private = to.is_loopback()
            || to.is_unspecified()
            || PRIVATE.iter().any(|(n, l)| (u32::from(to) ^ u32::from(*n)) >> (32 - *l as u32) == 0);
        // Loopback y 0.0.0.0 darían acceso a servicios internos de la PC.
        a.open && !to.is_loopback() && !to.is_unspecified() && (a.lan || !private)
            && !matches!(from, IpAddr::V4(f) if a.blocked.contains(&f))
    }
}

async fn dial(l: &Link, to: SocketAddrV4) -> io::Result<TcpStream> {
    let s = TcpSocket::new_v4()?;
    // Fija la interfaz de salida aunque la tabla de rutas prefiera otra.
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::{setsockopt, IPPROTO_IP, IP_UNICAST_IF, SOCKET};
    let idx = l.index.to_be_bytes();
    if unsafe { setsockopt(SOCKET(s.as_raw_socket() as usize), IPPROTO_IP.0, IP_UNICAST_IF, Some(&idx)) } != 0 {
        return Err(io::Error::last_os_error());
    }
    s.bind(SocketAddr::from((l.ip, 0)))?;
    timeout(Duration::from_secs(6), s.connect(to.into())).await.map_err(|_| io::ErrorKind::TimedOut)?
}

async fn connect(sh: &Shared, from: IpAddr, host: &str, port: u16) -> io::Result<(TcpStream, Arc<Link>)> {
    let found = lookup_host((host, port)).await?.filter_map(|a| match a {
        SocketAddr::V4(a) => Some(a),
        _ => None,
    });
    let to: Vec<_> = found.filter(|a| sh.allowed(from, *a.ip())).take(3).collect();
    if to.is_empty() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut last = io::Error::from(io::ErrorKind::NotConnected);
    for l in sh.order() {
        for a in &to {
            match dial(&l, *a).await {
                Ok(s) => {
                    lock(&l.state).1 = None;
                    return Ok((s, l));
                }
                Err(e) => last = e,
            }
        }
        // Un rechazo viene del destino, no de la red.
        if last.kind() != io::ErrorKind::ConnectionRefused {
            lock(&l.state).1 = Some(Instant::now() + Duration::from_secs(20));
        }
    }
    Err(last)
}

async fn relay(mut c: TcpStream, mut s: TcpStream, l: Arc<Link>, sh: &Shared, from: IpAddr) {
    let to = s.peer_addr().map(|a| a.ip());
    // Un permiso retirado también corta lo que ya estaba abierto.
    let revoked = async {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if !matches!(to, Ok(IpAddr::V4(to)) if sh.allowed(from, to)) {
                return;
            }
        }
    };
    l.conns.fetch_add(1, Relaxed);
    tokio::select! {
        r = copy_bidirectional(&mut c, &mut s) => if let Ok((a, b)) = r {
            l.bytes.fetch_add(a + b, Relaxed);
        },
        _ = revoked => {}
    }
    l.conns.fetch_sub(1, Relaxed);
}

async fn socks(mut c: TcpStream, from: IpAddr, sh: &Shared) -> io::Result<()> {
    let _ver = c.read_u8().await?;
    let n = c.read_u8().await? as usize;
    c.read_exact(&mut vec![0; n]).await?;
    c.write_all(&[5, 0]).await?;
    let mut h = [0; 4];
    c.read_exact(&mut h).await?;
    let host = match h[3] {
        1 => Ipv4Addr::from(c.read_u32().await?).to_string(),
        3 => {
            let n = c.read_u8().await? as usize;
            let mut b = vec![0; n];
            c.read_exact(&mut b).await?;
            String::from_utf8(b).map_err(|_| io::ErrorKind::InvalidData)?
        }
        _ => return c.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await,
    };
    let port = c.read_u16().await?;
    if h[1] != 1 {
        return c.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await;
    }
    match connect(sh, from, &host, port).await {
        Ok((s, l)) => {
            c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            relay(c, s, l, sh, from).await;
            Ok(())
        }
        Err(e) => {
            let code = if e.kind() == io::ErrorKind::PermissionDenied { 2 } else { 4 };
            c.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await
        }
    }
}

fn split_host(s: &str, default: u16) -> (String, u16) {
    match s.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_string(), p.parse().unwrap()),
        _ => (s.to_string(), default),
    }
}

async fn http(mut c: TcpStream, from: IpAddr, sh: &Shared) -> io::Result<()> {
    let mut head = Vec::new();
    let mut b = [0; 2048];
    let end = loop {
        let n = c.read(&mut b).await?;
        if n == 0 || head.len() > 32 * 1024 {
            return Ok(());
        }
        head.extend_from_slice(&b[..n]);
        if let Some(i) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
    };
    let text = String::from_utf8_lossy(&head[..end]).to_string();
    let mut first = text.lines().next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let tunnel = method == "CONNECT";
    let (host, port, first_line) = if tunnel {
        let (h, p) = split_host(target, 443);
        (h, p, None)
    } else if let Some(r) = target.strip_prefix("http://") {
        let (auth, path) = r.find('/').map_or((r, "/"), |i| r.split_at(i));
        let (h, p) = split_host(auth, 80);
        (h, p, Some(format!("{method} {path} HTTP/1.1\r\n")))
    } else {
        return c.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
    };
    match connect(sh, from, &host, port).await {
        Ok((mut s, l)) => {
            if let Some(line) = first_line {
                // Una petición por conexión: así la siguiente puede salir por otra red.
                let rest = text.split_once("\r\n").map_or("", |x| x.1).trim_end();
                let keep = rest.lines().filter(|h| {
                    let h = h.to_ascii_lowercase();
                    !h.starts_with("proxy-") && !h.starts_with("connection:")
                });
                let hdr: String = keep.map(|h| format!("{h}\r\n")).collect();
                s.write_all(format!("{line}{hdr}Connection: close\r\n\r\n").as_bytes()).await?;
            } else {
                c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await?;
            }
            s.write_all(&head[end..]).await?;
            relay(c, s, l, sh, from).await;
            Ok(())
        }
        Err(e) => {
            let code = if e.kind() == io::ErrorKind::PermissionDenied { "403 Forbidden" } else { "502 Bad Gateway" };
            c.write_all(format!("HTTP/1.1 {code}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await
        }
    }
}

pub struct Proxy(JoinHandle<()>);

impl Proxy {
    pub async fn start(ip: Ipv4Addr, port: u16, sh: Arc<Shared>) -> Res<Proxy> {
        let l = TcpListener::bind((ip, port))
            .await
            .map_err(|e| format!("El puerto {port} no está disponible para el combinador: {e}"))?;
        let limit = Arc::new(Semaphore::new(1024));
        Ok(Proxy(tokio::spawn(async move {
            loop {
                let Ok(p) = limit.clone().acquire_owned().await else { return };
                let Ok((c, from)) = l.accept().await else { continue };
                let sh = sh.clone();
                tokio::spawn(async move {
                    let _p = p;
                    let mut b = [0];
                    if let Ok(Ok(1)) = timeout(Duration::from_secs(10), c.peek(&mut b)).await {
                        let _ = if b[0] == 5 { socks(c, from.ip(), &sh).await } else { http(c, from.ip(), &sh).await };
                    }
                });
            }
        })))
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn link(n: &str, w: u32) -> Arc<Link> {
        Arc::new(Link::new(n.into(), n.into(), 1, Ipv4Addr::LOCALHOST, w))
    }
    #[test]
    fn reparte_segun_peso_y_evita_caidas() {
        let s = Shared::default();
        *s.links.write().unwrap() = vec![link("a", 3), link("b", 1)];
        let a = (0..40).filter(|_| s.order()[0].name == "a").count();
        assert_eq!(a, 30);
        lock(&s.links.read().unwrap()[0].state).1 = Some(Instant::now() + Duration::from_secs(9));
        assert!((0..9).all(|_| s.order()[0].name == "b"));
    }
    #[test]
    fn respeta_los_permisos_del_hotspot() {
        let s = Shared::default();
        let phone: IpAddr = "192.168.137.20".parse().unwrap();
        let (web, nas) = (Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(192, 168, 1, 9));
        assert!(!s.allowed(phone, web));
        *s.access.write().unwrap() = Access { open: true, lan: false, blocked: HashSet::new() };
        assert!(s.allowed(phone, web) && !s.allowed(phone, nas));
        s.access.write().unwrap().lan = true;
        assert!(s.allowed(phone, nas) && !s.allowed(phone, Ipv4Addr::LOCALHOST));
        s.access.write().unwrap().blocked.insert("192.168.137.20".parse().unwrap());
        assert!(!s.allowed(phone, web));
    }
    #[tokio::test]
    async fn retirar_el_permiso_corta_lo_abierto() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let (_client, c) = (TcpStream::connect(addr).await.unwrap(), l.accept().await.unwrap().0);
        let (s, _server) = (TcpStream::connect(addr).await.unwrap(), l.accept().await.unwrap().0);
        // Un móvil sin permisos: el destino es loopback, siempre prohibido para él.
        let sh = Shared::default();
        let phone = "192.168.137.20".parse().unwrap();
        timeout(Duration::from_secs(3), relay(c, s, link("a", 1), &sh, phone)).await.expect("sigue abierta");
    }
    #[tokio::test]
    async fn tunel_http_y_socks() {
        let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = echo.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut c, _) = echo.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut b = [0; 4];
                    c.read_exact(&mut b).await.unwrap();
                    c.write_all(&b).await.unwrap();
                });
            }
        });
        let s = Arc::new(Shared::default());
        *s.links.write().unwrap() = vec![link("lo", 1)];
        let _p = Proxy::start(Ipv4Addr::LOCALHOST, 41080, s).await.unwrap();
        let mut c = TcpStream::connect("127.0.0.1:41080").await.unwrap();
        c.write_all(format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\nhola").as_bytes()).await.unwrap();
        let mut b = vec![0; 39 + 4];
        c.read_exact(&mut b).await.unwrap();
        assert!(b.starts_with(b"HTTP/1.1 200") && b.ends_with(b"hola"));
        let mut c = TcpStream::connect("127.0.0.1:41080").await.unwrap();
        c.write_all(&[5, 1, 0]).await.unwrap();
        c.write_all(&[&[5, 1, 0, 1, 127, 0, 0, 1][..], &port.to_be_bytes(), b"hola"].concat()).await.unwrap();
        let mut b = [0; 16];
        c.read_exact(&mut b).await.unwrap();
        assert_eq!(&b[12..], b"hola");
    }
}
