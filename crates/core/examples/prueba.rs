//! Prueba real del motor en esta PC. Enciende el hotspot, comprueba cada pieza y restaura todo.
//! `cargo run -p hotspot-core --example prueba` : red sin internet, sin permisos.
//! Con administrador prueba además VPN, NAT, filtros, DNS y DHCP propio. El resultado queda en `prueba.txt`.
use hotspot_core::{config::Config, engine::Engine, nat};
use std::{fmt::Write, net::UdpSocket, thread::sleep, time::Duration};

fn ps(c: &str) -> String {
    nat::run("powershell", &["-NoProfile", "-Command", c]).unwrap_or_else(|e| format!("ERROR {e}"))
}

fn dns(gw: &str, name: &str) -> String {
    let ask = || -> std::io::Result<String> {
        let s = UdpSocket::bind("0.0.0.0:0")?;
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut q = vec![9, 9, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        for l in name.split('.') {
            q.push(l.len() as u8);
            q.extend_from_slice(l.as_bytes());
        }
        q.extend_from_slice(&[0, 0, 1, 0, 1]);
        s.send_to(&q, (gw, 53))?;
        let mut b = [0; 1024];
        let (n, _) = s.recv_from(&mut b)?;
        Ok(format!("rcode={} respuestas={} fin={:?}", b[3] & 15, b[7], &b[n - 4..n]))
    };
    ask().unwrap_or_else(|e| format!("ERROR {e}"))
}

/// Pide dirección como un móvil y muestra todas las ofertas. Por difusión debe haber una sola, con DNS.
/// Directa a la puerta, como en una renovación, ninguna oferta puede venir sin DNS.
fn offers(gw: &str, to: &str) -> String {
    use socket2::{Domain, Socket, Type};
    let ask = || -> std::io::Result<String> {
        let k = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
        k.set_reuse_address(true)?;
        k.set_broadcast(true)?;
        k.set_read_timeout(Some(Duration::from_secs(2)))?;
        k.bind(&format!("{gw}:68").parse::<std::net::SocketAddr>().unwrap().into())?;
        let s: UdpSocket = k.into();
        let mut p = vec![0u8; 240];
        p[..8].copy_from_slice(&[1, 1, 6, 0, 0x51, 0x52, 0x53, 0x54]);
        p[10] = 0x80;
        p[28..34].copy_from_slice(&[2, 0, 0, 1, 2, 3]);
        p[236..].copy_from_slice(&[99, 130, 83, 99]);
        p.extend_from_slice(&[53, 1, 1, 55, 3, 1, 3, 6, 255]);
        p.resize(300, 0);
        s.send_to(&p, (to, 67))?;
        let (mut b, mut out) = ([0u8; 1500], vec![]);
        while let Ok((n, from)) = s.recv_from(&mut b) {
            if b[0] != 2 || b[4..8] != [0x51, 0x52, 0x53, 0x54] {
                continue;
            }
            let (mut i, mut o) = (240, vec![]);
            while i + 1 < n && b[i] != 255 {
                let l = b[i + 1] as usize;
                match b[i] {
                    0 => {
                        i += 1;
                        continue;
                    }
                    3 => o.push(format!("router {:?}", &b[i + 2..i + 2 + l])),
                    6 => o.push(format!("DNS {:?}", &b[i + 2..i + 2 + l])),
                    _ => {}
                }
                i += 2 + l;
            }
            out.push(format!("{from} ofrece {:?} {}", &b[16..20], o.join(" ")));
        }
        Ok(format!("{} -> {}", out.len(), out.join(" ; ")))
    };
    ask().unwrap_or_else(|e| format!("ERROR {e}"))
}

const SYS: &str = "'NAT: '+((Get-NetNat|%{$_.Name+' '+$_.InternalIPInterfaceAddressPrefix}) -join ', ');'Reenvio: '+((Get-NetIPInterface -AddressFamily IPv4|?{$_.Forwarding -eq 'Enabled'}|%{$_.InterfaceAlias}) -join ', ');'Firewall: '+@(Get-NetFirewallRule -DisplayName DaleWifi -EA SilentlyContinue).Count;'IP hotspot: '+((Get-NetIPAddress -AddressFamily IPv4|?{$_.InterfaceAlias -like 'Local Area*' -and $_.IPAddress -like '192.168*'}|%{$_.IPAddress}) -join ', ');'Internet PC: '+(Test-Connection 1.1.1.1 -Count 1 -Quiet)";

fn main() {
    let mut out = String::new();
    // Carpeta aparte: no toca los ajustes guardados de la app.
    std::env::set_var("LOCALAPPDATA", std::env::temp_dir().join("DaleWifi-prueba"));
    let e = Engine::new();
    let admin = nat::elevated();
    let base = Config { ssid: "DaleWifi-prueba".into(), adblock: true, ..Default::default() };
    let mut cases = vec![("sin internet", Config { source: "none".into(), adblock: false, ..base.clone() })];
    if admin {
        cases = vec![
            ("automático + solo VPN", Config { vpn_only: true, ..base.clone() }),
            ("rango propio + ahorro de datos", Config { custom_range: true, subnet: "192.168.77".into(), metered: true, ..base }),
        ];
        let _ = writeln!(out, "ANTES\n{}\n", ps(SYS));
    }
    for (name, c) in cases {
        let _ = writeln!(out, "== {name}");
        if let Err(x) = e.save_all(c, Default::default()).and_then(|_| e.start()) {
            let _ = writeln!(out, "FALLO: {x}\n");
            continue;
        }
        sleep(Duration::from_secs(4));
        let s = e.status();
        let gw = s.gateway.unwrap().to_string();
        let _ = writeln!(
            out,
            "estado={:?} puerta={gw} salida={:?} vpn={} cortado={} por_dispositivo={} avisos={:?} error={:?}",
            s.state, s.egress.map(|e| e.name), s.protected, s.cut, s.per_device, s.warnings, s.error
        );
        let _ = writeln!(out, "DNS example.com: {}\nDNS doubleclick.net: {}", dns(&gw, "example.com"), dns(&gw, "ad.doubleclick.net"));
        let _ = writeln!(out, "Ofertas DHCP: {}\nOfertas directas: {}", offers(&gw, "255.255.255.255"), offers(&gw, &gw));
        if admin {
            let _ = writeln!(out, "{}", ps(SYS));
        }
        let _ = writeln!(out, "QR: {}", e.qr().map_or_else(|x| x, |q| format!("{} bytes", q.len())));
        e.stop();
        let _ = writeln!(out);
    }
    if admin {
        sleep(Duration::from_secs(2));
        let _ = writeln!(out, "DESPUÉS\n{}", ps(SYS));
    }
    println!("{out}");
    if let Some(p) = std::env::args().nth(1) {
        let _ = std::fs::write(p, out);
    }
}
