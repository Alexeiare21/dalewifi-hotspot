//! NAT, cortafuegos del sistema y cambios por deshacer en Linux. El NAT es una tabla propia de nftables.
use crate::{net, net::Adapter, softap, Res};
use std::{
    io::Write,
    net::Ipv4Addr,
    process::{Command, Stdio},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Nft,
}

/// El servicio corre como root: los programas se buscan solo donde los instala el sistema.
const PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

fn command(cmd: &str, args: &[&str]) -> Command {
    let mut c = Command::new(cmd);
    // En inglés y sin colores, para que las respuestas se puedan leer.
    c.args(args).env("PATH", PATH).env("LC_ALL", "C").env("NO_COLOR", "1").stdin(Stdio::null());
    c
}

fn answer(cmd: &str, o: std::io::Result<std::process::Output>) -> Res<String> {
    let o = o.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("Falta el programa {cmd}. Instálalo con el gestor de paquetes."),
        _ => format!("{cmd}: {e}"),
    })?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).trim().to_string());
    }
    let t = [&o.stderr, &o.stdout].map(|b| String::from_utf8_lossy(b).trim().to_string());
    Err(t.iter().find(|t| !t.is_empty()).and_then(|t| t.lines().next()).unwrap_or("error desconocido").to_string())
}

pub fn run(cmd: &str, args: &[&str]) -> Res<String> {
    answer(cmd, command(cmd, args).output())
}

/// Como `run`, con `input` por la entrada estándar.
pub fn feed(cmd: &str, args: &[&str], input: &str) -> Res<String> {
    let go = || {
        let mut c = command(cmd, args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        // Si el programa termina antes de leerlo todo, su mensaje dice más que el error de escritura.
        let _ = c.stdin.take().map(|mut i| i.write_all(input.as_bytes()));
        c.wait_with_output()
    };
    answer(cmd, go())
}

/// Sustituye una tabla entera de una vez: nunca queda a medias.
pub fn table(name: &str, body: &str) -> Res<()> {
    feed("nft", &["-f", "-"], &format!("table {name} {{}}\ndelete table {name}\ntable {name} {{\n{body}}}\n")).map(drop)
}

pub fn drop_table(name: &str) {
    let _ = feed("nft", &["-f", "-"], &format!("table {name} {{}}\ndelete table {name}\n"));
}

pub fn elevated() -> bool {
    unsafe { libc::geteuid() == 0 }
}

const NAT: &str = "ip dalewifi_nat";
const GUARD: &str = "ip dalewifi_guard";

fn nat_rules(gateway: Ipv4Addr, private: &str) -> String {
    let [a, b, c, _] = gateway.octets();
    format!(
        "chain salida {{ type nat hook postrouting priority srcnat; policy accept;\n\
         ip saddr {a}.{b}.{c}.0/24 oifname != \"{private}\" masquerade\n}}\n\
         chain mss {{ type filter hook forward priority mangle; policy accept;\n\
         iifname \"{private}\" tcp flags syn / syn,rst tcp option maxseg size set rt mtu\n\
         oifname \"{private}\" tcp flags syn / syn,rst tcp option maxseg size set rt mtu\n}}\n"
    )
}

/// Sigue la tabla de rutas: al conectar una VPN, el hotspot pasa a ella sin tocar nada.
pub fn enable(gateway: Ipv4Addr, _egress: Option<&Adapter>, private: &str, _: &mut Journal) -> Res<Kind> {
    table(NAT, &nat_rules(gateway, private)).map_err(|e| format!("No se pudo activar NAT: {e}"))?;
    Ok(Kind::Nft)
}

pub fn disable(_: Kind, _: &mut Journal) {
    drop_table(NAT);
}

/// Nada que cambiar: el NAT vale para cualquier salida.
pub fn moved(_: Kind, _: &Adapter, _: &str, _: &mut Journal) -> Res<()> {
    Ok(())
}

/// Al activar el reenvío en una red, un vecino de ella podría usar esta PC como router, incluso hacia la VPN.
/// Se cierra ese paso en las que activó la app; lo que ya reenviaba el sistema no se toca.
pub fn guard(opened: &[String], private: &str) -> Res<()> {
    let list: Vec<_> = opened.iter().filter(|d| *d != private).map(|d| format!("\"{d}\"")).collect();
    if list.is_empty() {
        drop_table(GUARD);
        return Ok(());
    }
    table(
        GUARD,
        &format!(
            "chain paso {{ type filter hook forward priority -10; policy accept;\n\
             oifname \"{private}\" accept\n ct status dnat accept\n iifname {{ {} }} drop\n}}\n",
            list.join(", ")
        ),
    )
}

/// Reglas de iptables para los sistemas que descartan todo lo reenviado, como los que llevan ufw o Docker.
fn holes(dev: &str) -> [Vec<&str>; 3] {
    const NOTE: [&str; 6] = ["-m", "comment", "--comment", "dalewifi", "-j", "ACCEPT"];
    [["INPUT", "-i"], ["FORWARD", "-i"], ["FORWARD", "-o"]].map(|[chain, way]| [&[chain, way, dev][..], &NOTE].concat())
}

/// Deja pasar en el cortafuegos del sistema lo que ya filtran las reglas de esta app. Repetirlo no añade nada:
/// así se repone si el cortafuegos se recarga.
pub fn open_firewall(dev: &str) -> Res<()> {
    let mut last = Ok(());
    if run("firewall-cmd", &["--state"]).is_ok() {
        let zone = run("firewall-cmd", &["--get-zone-of-interface", dev]);
        if zone.as_deref() != Ok("trusted") {
            last = run("firewall-cmd", &["--zone=trusted", "--change-interface", dev]).map(drop);
        }
    }
    if run("iptables", &["-V"]).is_ok() {
        for h in holes(dev) {
            if run("iptables", &[&["-w", "3", "-C"][..], &h].concat()).is_err() {
                last = run("iptables", &[&["-w", "3", "-I"][..], &h].concat()).map(drop).and(last);
            }
        }
    }
    last.map_err(|e| format!("Cortafuegos del sistema: {e}"))
}

pub fn close_firewall(dev: &str) {
    if run("firewall-cmd", &["--state"]).is_ok() {
        let _ = run("firewall-cmd", &["--zone=trusted", "--remove-interface", dev]);
    }
    for h in holes(dev) {
        for _ in 0..4 {
            if run("iptables", &[&["-w", "3", "-D"][..], &h].concat()).is_err() {
                break;
            }
        }
    }
}

/// Lo abre `Wfp::apply`, que sabe con qué adaptador se trabaja.
pub fn firewall(_: bool) -> Res<()> {
    Ok(())
}

/// Lo gestiona la ventana: es un ajuste de cada usuario, no del servicio.
pub fn autostart(_: bool) -> Res<()> {
    Ok(())
}

/// Cambios del sistema por deshacer. Se guardan en disco para poder revertirlos tras un cierre inesperado.
#[derive(serde::Serialize, serde::Deserialize, Default, Debug)]
#[serde(default)]
pub struct Journal {
    pub forwarding: Vec<String>,
    pub metric: Option<(String, Option<u32>)>,
    pub ip: Option<(String, Ipv4Addr)>,
    pub power: Option<crate::power::Saved>,
}

impl Journal {
    fn path() -> std::path::PathBuf {
        crate::config::Config::dir().join("restaurar.json")
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(crate::config::Config::dir());
        let _ = std::fs::write(Self::path(), serde_json::to_vec(self).unwrap_or_default());
    }
    pub fn load() -> Option<Journal> {
        serde_json::from_slice(&std::fs::read(Self::path()).ok()?).ok()
    }
    /// Devuelve el sistema a su estado previo.
    pub fn undo(&mut self) {
        let list = net::adapters().unwrap_or_default();
        let find = |id: &str| list.iter().find(|a| a.id == id).map(|a| a.index);
        for i in self.forwarding.iter().filter_map(|id| find(id)) {
            let _ = net::set_forwarding(i, false);
        }
        drop_table(GUARD);
        if let Some(i) = self.metric.as_ref().and_then(|(id, _)| find(id)) {
            let _ = net::set_metric(i, None);
        }
        if let Some((id, ip)) = &self.ip {
            if let Some(i) = find(id) {
                net::remove_ip(i, *ip);
            }
        }
        if let Some(p) = &self.power {
            crate::power::restore(p);
        }
        *self = Journal::default();
        let _ = std::fs::remove_file(Self::path());
    }
    /// Limpia los restos de una ejecución anterior que no terminó bien.
    pub fn recover() {
        softap::clean();
        if let Some(mut j) = Self::load() {
            for t in [NAT, crate::wfp::TABLE, crate::traffic::TABLE] {
                drop_table(t);
            }
            let wired = crate::config::Config::load().wired_adapter;
            [net::AP, &wired].into_iter().filter(|d| !d.is_empty()).for_each(close_firewall);
            j.undo();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn el_nat_solo_afecta_al_hotspot() {
        let t = nat_rules(Ipv4Addr::new(192, 168, 50, 1), "dalewifi0");
        assert!(t.contains("ip saddr 192.168.50.0/24 oifname != \"dalewifi0\" masquerade"));
    }
    #[test]
    fn los_errores_se_entienden() {
        assert!(run("no-existe-este-programa", &[]).unwrap_err().contains("Falta el programa"));
        assert_eq!(feed("cat", &[], "hola").unwrap(), "hola");
        assert!(run("sh", &["-c", "echo malo >&2; exit 3"]).unwrap_err() == "malo");
    }
    #[test]
    fn lee_restos_de_una_version_anterior() {
        let j: Journal = serde_json::from_str(r#"{"forwarding":["wlan0"]}"#).unwrap();
        assert!(j.forwarding == ["wlan0"] && j.power.is_none());
    }
}
