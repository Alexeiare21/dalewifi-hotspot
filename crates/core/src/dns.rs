//! Servidor DNS del hotspot: reenvía al DNS elegido y descarta dominios de anuncios.
use crate::Res;
use std::{
    collections::HashSet,
    io,
    net::Ipv4Addr,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, RwLock,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::Semaphore,
    task::JoinHandle,
    time::timeout,
};

pub const LIST_URL: &str = "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts";
/// Funciona sin descargar nada. La lista completa se obtiene desde Preferencias.
const SEED: &str = "doubleclick.net googlesyndication.com googleadservices.com google-analytics.com adservice.google.com \
admob.com app-measurement.com adnxs.com adsrvr.org amazon-adsystem.com criteo.com criteo.net taboola.com outbrain.com \
pubmatic.com rubiconproject.com openx.net casalemedia.com smartadserver.com scorecardresearch.com quantserve.com \
moatads.com unityads.unity3d.com applovin.com applvn.com inmobi.com mopub.com chartboost.com vungle.com supersonicads.com \
adcolony.com startappservice.com appsflyer.com adjust.com hotjar.com popads.net propellerads.com adsterra.com exoclick.com";

#[derive(Default)]
pub struct Shared {
    pub upstream: RwLock<Vec<Ipv4Addr>>,
    pub list: RwLock<HashSet<String>>,
    pub adblock: AtomicBool,
    /// Con "solo VPN" y la VPN caída no se consulta nada: también filtraría datos.
    pub closed: AtomicBool,
    pub blocked: AtomicU64,
    pub queries: AtomicU64,
}

fn list_path() -> std::path::PathBuf {
    crate::config::Config::dir().join("anuncios.txt")
}

fn parse_list(text: &str) -> HashSet<String> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split('#').next()?.split_whitespace();
            let first = w.next()?;
            let d = if first == "0.0.0.0" || first == "127.0.0.1" { w.next()? } else { first };
            (d.contains('.') && d.parse::<Ipv4Addr>().is_err() && d.len() < 254).then(|| d.to_ascii_lowercase())
        })
        .collect()
}

impl Shared {
    pub fn load_list(&self) {
        let mut l: HashSet<String> = SEED.split_whitespace().map(String::from).collect();
        if let Ok(t) = std::fs::read_to_string(list_path()) {
            l.extend(parse_list(&t));
        }
        *self.list.write().unwrap() = l;
    }

    /// Descarga la lista de StevenBlack (licencia MIT) y devuelve cuántos dominios hay.
    pub fn download_list(&self) -> Res<usize> {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(40)).build();
        let r = agent.get(LIST_URL).call().map_err(|e| format!("No se pudo descargar la lista: {e}"))?;
        let mut t = String::new();
        io::Read::read_to_string(&mut io::Read::take(r.into_reader(), 32 << 20), &mut t).map_err(|e| e.to_string())?;
        if parse_list(&t).len() < 1000 {
            return Err("La lista descargada no es válida. Se conserva la anterior.".into());
        }
        std::fs::create_dir_all(crate::config::Config::dir()).map_err(|e| e.to_string())?;
        std::fs::write(list_path(), &t).map_err(|e| e.to_string())?;
        self.load_list();
        Ok(self.list.read().unwrap().len())
    }

    fn is_ad(&self, name: &str) -> bool {
        let l = self.list.read().unwrap();
        let mut rest = name;
        loop {
            if l.contains(rest) {
                return true;
            }
            match rest.split_once('.') {
                Some((_, r)) if r.contains('.') => rest = r,
                _ => return false,
            }
        }
    }

    /// Respuesta inmediata, o `None` si hay que preguntar al DNS externo.
    fn local(&self, q: &[u8]) -> Option<Vec<u8>> {
        self.queries.fetch_add(1, Relaxed);
        if self.closed.load(Relaxed) {
            return Some(reply(q, 2, false));
        }
        let (name, qtype, _) = question(q)?;
        if self.adblock.load(Relaxed) && self.is_ad(&name) {
            self.blocked.fetch_add(1, Relaxed);
            return Some(reply(q, 0, qtype == 1));
        }
        None
    }
}

/// Nombre, tipo y final de la primera pregunta.
fn question(q: &[u8]) -> Option<(String, u16, usize)> {
    if q.len() < 17 || u16::from_be_bytes([q[4], q[5]]) != 1 {
        return None;
    }
    let (mut i, mut name) = (12, String::new());
    loop {
        let n = *q.get(i)? as usize;
        i += 1;
        if n == 0 {
            break;
        }
        if n > 63 {
            return None;
        }
        if !name.is_empty() {
            name.push('.');
        }
        name.push_str(&String::from_utf8_lossy(q.get(i..i + n)?).to_ascii_lowercase());
        i += n;
    }
    let t = u16::from_be_bytes([*q.get(i)?, *q.get(i + 1)?]);
    q.get(i + 3)?;
    Some((name, t, i + 4))
}

/// Construye una respuesta con el código dado. Con `zero` añade el registro A 0.0.0.0.
fn reply(q: &[u8], rcode: u8, zero: bool) -> Vec<u8> {
    let end = question(q).map(|x| x.2);
    let mut o = q[..end.unwrap_or(12).min(q.len())].to_vec();
    if o.len() < 12 {
        return o;
    }
    o[2] = 0x80 | (q[2] & 0x79);
    o[3] = 0x80 | rcode;
    o[4..12].fill(0);
    o[5] = end.is_some() as u8;
    if zero && end.is_some() {
        o[7] = 1;
        o.extend_from_slice(&[0xC0, 12, 0, 1, 0, 1, 0, 0, 1, 44, 0, 4, 0, 0, 0, 0]);
    }
    o
}

async fn forward_udp(q: &[u8], ups: &[Ipv4Addr]) -> Option<Vec<u8>> {
    // Dos vueltas: en enlaces con pérdidas, repetir pronto evita que el dispositivo espere.
    for u in ups.iter().chain(ups) {
        let ask = async {
            // Un puerto nuevo y aleatorio por consulta dificulta falsificar respuestas.
            let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
            s.connect((*u, 53)).await?;
            s.send(q).await?;
            let mut b = vec![0u8; 4096];
            loop {
                let n = s.recv(&mut b).await?;
                if n >= 12 && b[..2] == q[..2] {
                    b.truncate(n);
                    return io::Result::Ok(b);
                }
            }
        };
        if let Ok(Ok(r)) = timeout(Duration::from_millis(1200), ask).await {
            return Some(r);
        }
    }
    None
}

async fn serve_tcp(mut c: TcpStream, sh: Arc<Shared>) -> io::Result<()> {
    loop {
        let n = c.read_u16().await? as usize;
        if n < 12 {
            return Ok(());
        }
        let mut q = vec![0; n];
        c.read_exact(&mut q).await?;
        let r = match sh.local(&q) {
            Some(r) => r,
            None => {
                let up = sh.upstream.read().unwrap().first().copied().ok_or(io::ErrorKind::NotConnected)?;
                let mut s = TcpStream::connect((up, 53)).await?;
                s.write_u16(n as u16).await?;
                s.write_all(&q).await?;
                let m = s.read_u16().await? as usize;
                let mut b = vec![0; m];
                s.read_exact(&mut b).await?;
                b
            }
        };
        c.write_u16(r.len() as u16).await?;
        c.write_all(&r).await?;
    }
}

pub struct Dns(Vec<JoinHandle<()>>);

impl Dns {
    pub async fn start(ip: Ipv4Addr, port: u16, sh: Arc<Shared>) -> Res<Dns> {
        let err = |e: io::Error| format!("No se pudo iniciar el DNS del hotspot: {e}");
        let udp = Arc::new(UdpSocket::bind((ip, port)).await.map_err(err)?);
        let tcp = TcpListener::bind((ip, port)).await.map_err(err)?;
        let limit = Arc::new(Semaphore::new(512));
        let (s2, l2) = (sh.clone(), limit.clone());
        let a = tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            loop {
                // Windows devuelve error aquí si un cliente cerró su puerto. No es motivo para parar.
                let Ok((n, from)) = udp.recv_from(&mut buf).await else { continue };
                if n < 12 || buf[2] & 0x80 != 0 {
                    continue;
                }
                let Ok(p) = limit.clone().try_acquire_owned() else { continue };
                let (q, udp, sh) = (buf[..n].to_vec(), udp.clone(), sh.clone());
                tokio::spawn(async move {
                    let _p = p;
                    let r = match sh.local(&q) {
                        Some(r) => r,
                        None => {
                            let ups = sh.upstream.read().unwrap().clone();
                            forward_udp(&q, &ups).await.unwrap_or_else(|| reply(&q, 2, false))
                        }
                    };
                    let _ = udp.send_to(&r, from).await;
                });
            }
        });
        let b = tokio::spawn(async move {
            loop {
                let Ok((c, _)) = tcp.accept().await else { continue };
                let Ok(p) = l2.clone().try_acquire_owned() else { continue };
                let sh = s2.clone();
                tokio::spawn(async move {
                    let _p = p;
                    let _ = timeout(Duration::from_secs(20), serve_tcp(c, sh)).await;
                });
            }
        });
        Ok(Dns(vec![a, b]))
    }
}

impl Drop for Dns {
    fn drop(&mut self) {
        self.0.iter().for_each(|t| t.abort());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn query(name: &str, t: u8) -> Vec<u8> {
        let mut q = vec![7, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        for l in name.split('.') {
            q.push(l.len() as u8);
            q.extend_from_slice(l.as_bytes());
        }
        q.extend_from_slice(&[0, 0, t, 0, 1]);
        q
    }
    #[test]
    fn bloquea_subdominios() {
        let s = Shared::default();
        *s.list.write().unwrap() = parse_list("# x\n0.0.0.0 0.0.0.0\n0.0.0.0 ads.example.com # y\nDoubleClick.net\n");
        assert_eq!(s.list.read().unwrap().len(), 2);
        assert!(s.is_ad("stats.g.doubleclick.net") && s.is_ad("ads.example.com"));
        assert!(!s.is_ad("example.com") && !s.is_ad("notdoubleclick.net"));
        assert!(s.local(&query("a.doubleclick.net", 1)).is_none(), "apagado no bloquea");
        s.adblock.store(true, Relaxed);
        let r = s.local(&query("a.doubleclick.net", 1)).unwrap();
        assert_eq!((r[0], r[7], &r[r.len() - 4..]), (7, 1, &[0u8, 0, 0, 0][..]));
        assert_eq!(s.local(&query("a.doubleclick.net", 28)).unwrap()[7], 0);
        assert_eq!(s.blocked.load(Relaxed), 2);
    }
    #[test]
    fn cerrado_no_consulta() {
        let s = Shared::default();
        s.closed.store(true, Relaxed);
        assert_eq!(s.local(&query("example.com", 1)).unwrap()[3] & 15, 2);
    }
    #[test]
    fn soporta_basura() {
        assert!(question(&[0; 5]).is_none());
        let mut q = query("a.com", 1);
        q.truncate(15);
        assert!(question(&q).is_none());
        assert_eq!(reply(&q, 2, true).len(), 12);
    }
    #[tokio::test]
    async fn responde_por_udp() {
        let s = Arc::new(Shared::default());
        s.load_list();
        s.adblock.store(true, Relaxed);
        let port = 45353;
        let _d = Dns::start(Ipv4Addr::LOCALHOST, port, s).await.unwrap();
        let c = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        c.send_to(&query("ad.doubleclick.net", 1), (Ipv4Addr::LOCALHOST, port)).await.unwrap();
        let mut b = [0; 512];
        let (n, _) = timeout(Duration::from_secs(3), c.recv_from(&mut b)).await.unwrap().unwrap();
        assert_eq!(&b[n - 4..n], &[0, 0, 0, 0]);
    }
}
