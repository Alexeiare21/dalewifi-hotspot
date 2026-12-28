//! Decide cuándo la PC se ha quedado sin internet de verdad, sin confundirlo con un corte breve.
use std::{
    net::{Ipv4Addr, SocketAddr},
    os::windows::io::AsRawSocket,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::Win32::Networking::WinSock::{setsockopt, IPPROTO_IP, IP_UNICAST_IF, SOCKET};

/// Un router que se reinicia o un Wi-Fi que salta de banda no deben apagar el hotspot.
pub const PATIENCE: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Net {
    NoRoute,
    Unreachable,
    Online,
}

#[derive(Default)]
pub struct Outage {
    since: Option<Instant>,
    /// La prueba funcionó alguna vez. Si no, puede que un cortafuegos la bloquee y no vale como señal.
    proven: bool,
}

impl Outage {
    pub fn reset(&mut self) {
        self.since = None;
    }
    fn usable(&mut self, n: Net) -> bool {
        self.proven |= n == Net::Online;
        n == Net::Online || (n == Net::Unreachable && !self.proven)
    }
    /// Lleva sin internet lo bastante como para pausar.
    pub fn lasting(&mut self, n: Net, now: Instant) -> bool {
        if self.usable(n) {
            self.since = None;
            return false;
        }
        now.duration_since(*self.since.get_or_insert(now)) >= PATIENCE
    }
    pub fn over(&mut self, n: Net) -> bool {
        let ok = self.usable(n);
        if ok {
            self.since = None;
        }
        ok
    }
}

/// Abre una conexión a varios servidores a la vez y basta con que conteste uno.
/// Con `index` sale por esa interfaz aunque la ruta de Windows prefiera otra.
pub fn reachable(index: Option<u32>) -> bool {
    let (tx, rx) = mpsc::channel();
    for ip in [[1, 1, 1, 1], [8, 8, 8, 8], [9, 9, 9, 9]] {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(dial(Ipv4Addr::from(ip), index).is_ok());
        });
    }
    drop(tx);
    rx.iter().any(|ok| ok)
}

fn dial(ip: Ipv4Addr, index: Option<u32>) -> std::io::Result<()> {
    let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)?;
    if let Some(i) = index {
        let r = unsafe { setsockopt(SOCKET(s.as_raw_socket() as usize), IPPROTO_IP.0, IP_UNICAST_IF, Some(&i.to_be_bytes())) };
        if r != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    s.connect_timeout(&SocketAddr::from((ip, 443)).into(), Duration::from_secs(6))
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Duration = Duration::from_secs(1);
    #[test]
    fn solo_pausa_si_el_corte_dura() {
        let (mut o, t) = (Outage::default(), Instant::now());
        assert!(!o.lasting(Net::NoRoute, t));
        assert!(!o.lasting(Net::NoRoute, t + 44 * S));
        assert!(!o.lasting(Net::Online, t + 45 * S));
        assert!(!o.lasting(Net::Unreachable, t + 46 * S));
        assert!(o.lasting(Net::Unreachable, t + 91 * S));
        assert!(!o.over(Net::Unreachable));
        assert!(o.over(Net::Online));
    }
    #[test]
    fn un_cortafuegos_que_bloquea_la_prueba_no_pausa() {
        let (mut o, t) = (Outage::default(), Instant::now());
        assert!(!o.lasting(Net::Unreachable, t));
        assert!(!o.lasting(Net::Unreachable, t + 500 * S));
        assert!(o.over(Net::Unreachable));
    }
}
