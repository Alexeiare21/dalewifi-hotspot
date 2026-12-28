//! Reglas sobre los dispositivos, con nftables. Cumple el papel de la Windows Filtering Platform en Windows.
//! Aquí sí se ve el tráfico reenviado con sus direcciones, así que aislar también protege la red local.
use crate::{
    nat,
    net::{self, fmt_mac},
    Res,
};
use std::net::Ipv4Addr;

pub const TABLE: &str = "inet dalewifi";

pub struct Policy<'a> {
    pub private_if: u32,
    pub allow_internet: bool,
    /// Conectarse a los programas y carpetas de la PC.
    pub allow_pc: bool,
    pub vpn_only: bool,
    /// Interfaz VPN que lleva ahora la ruta a internet.
    pub vpn_if: Option<u32>,
    pub blocked: &'a [[u8; 6]],
    /// Sin acceso a la PC ni a la red local aunque los demás lo tengan.
    pub isolated: &'a [([u8; 6], Ipv4Addr)],
    pub gateway: Ipv4Addr,
    /// Puerto del combinador, si está activo.
    pub proxy: Option<u16>,
}

/// Lo que se pide a nftables y para qué interfaz.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Rules {
    dev: String,
    text: String,
}

const LOCAL: &str = "10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 100.64.0.0/10, 169.254.0.0/16";

/// Traduce la política a reglas.
pub fn rules(p: &Policy) -> Rules {
    let dev = net::name(p.private_if).unwrap_or_else(|| net::AP.into());
    let vpn = p.vpn_if.and_then(net::name);
    // Las descargas de un bloqueado llegan por IP: su dirección física solo se ve en lo que él envía.
    let ips: Vec<Ipv4Addr> = net::neighbors(p.private_if).iter().filter(|n| p.blocked.contains(&net::parse_mac(&n.mac))).map(|n| n.ip).collect();
    let text = render(p, &dev, vpn.as_deref(), &ips);
    Rules { dev, text }
}

fn render(p: &Policy, dev: &str, vpn: Option<&str>, blocked_ips: &[Ipv4Addr]) -> String {
    let gw = p.gateway;
    let set = |name: &str, kind: &str, list: Vec<String>| {
        let e = if list.is_empty() { String::new() } else { format!(" elements = {{ {} }}", list.join(", ")) };
        format!("set {name} {{ type {kind};{e} }}\n")
    };
    let mut t = set("bloqueados", "ether_addr", p.blocked.iter().map(|m| fmt_mac(m)).collect());
    t += &set("bloqueados_ip", "ipv4_addr", blocked_ips.iter().map(|i| i.to_string()).collect());
    let mut macs: Vec<_> = p.isolated.iter().map(|(m, _)| fmt_mac(m)).collect();
    macs.dedup();
    t += &set("aislados", "ether_addr", macs);

    t += "chain entrada { type filter hook input priority -10; policy accept;\n";
    // Nadie de otra red debe llegar al DNS ni al proxy del hotspot.
    t += &format!("iifname != {{ \"{dev}\", \"lo\" }} ip daddr {gw} drop\niifname != \"{dev}\" accept\n");
    t += "ether saddr @bloqueados drop\n";
    t += &format!("meta nfproto ipv4 udp dport 67 accept\nip daddr {gw} meta l4proto {{ tcp, udp }} th dport 53 accept\n");
    // Las respuestas a lo que abre la propia PC siguen entrando.
    t += "ct state established,related accept\n";
    // Sin el combinador, que da acceso a la red local.
    t += "ether saddr @aislados drop\n";
    if !p.allow_pc {
        if let Some(port) = p.proxy {
            t += &format!("ip daddr {gw} tcp dport {port} accept\n");
        }
        t += "drop\n";
    }
    t += "}\nchain paso { type filter hook forward priority -10; policy accept;\n";
    t += &format!("iifname != \"{dev}\" oifname != \"{dev}\" accept\n");
    // El hotspot no reparte IPv6: que no se cuele por ahí nada fuera de la VPN.
    t += "meta nfproto ipv6 drop\nether saddr @bloqueados drop\n";
    t += &format!("oifname \"{dev}\" ip daddr @bloqueados_ip drop\n");
    match (p.allow_internet, p.vpn_only, vpn) {
        (false, _, _) | (true, true, None) => t += "drop\n",
        (true, true, Some(v)) => {
            t += &format!("iifname \"{dev}\" oifname != \"{v}\" drop\noifname \"{dev}\" iifname != \"{v}\" drop\n");
        }
        (true, false, _) => {}
    }
    t += &format!("ether saddr @aislados ip daddr {{ {LOCAL} }} drop\n");
    // Desde fuera solo entran respuestas.
    t += &format!("oifname \"{dev}\" ct state new drop\n}}\n");
    t
}

pub struct Wfp {
    now: Rules,
    /// Adaptador con paso abierto en el cortafuegos del sistema.
    open: Option<String>,
}

impl Wfp {
    pub fn open() -> Res<Wfp> {
        nat::run("nft", &["--version"])?;
        Ok(Wfp { now: Rules::default(), open: None })
    }

    pub fn apply(&mut self, rules: &Rules) -> Res<()> {
        if self.now != *rules {
            nat::table(TABLE, &rules.text).map_err(|e| format!("Filtro de red: {e}"))?;
            self.now = rules.clone();
        }
        if self.open.as_ref() != Some(&rules.dev) {
            self.open = Some(rules.dev.clone());
            nat::open_firewall(&rules.dev)?;
        }
        Ok(())
    }

    /// Repone el paso si alguien recargó el cortafuegos o borró las reglas.
    pub fn keep(&mut self) {
        if let Some(d) = &self.open {
            let _ = nat::open_firewall(d);
            if nat::run("nft", &["list", "table", "inet", "dalewifi"]).is_err() {
                let _ = nat::table(TABLE, &self.now.text);
            }
        }
    }

    /// Aquí no hay otro DHCP que silenciar.
    pub fn mute_system_dhcp(&self, _: &[Ipv4Addr]) -> Res<()> {
        Ok(())
    }
}

impl Drop for Wfp {
    fn drop(&mut self) {
        if let Some(d) = &self.open {
            nat::close_firewall(d);
        }
        nat::drop_table(TABLE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn policy() -> Policy<'static> {
        Policy { private_if: 0, allow_internet: true, allow_pc: true, vpn_only: false, vpn_if: None, blocked: &[], isolated: &[], gateway: Ipv4Addr::new(192, 168, 137, 1), proxy: None }
    }
    fn forward(t: &str) -> &str {
        t.split("chain paso").nth(1).unwrap()
    }
    #[test]
    fn solo_vpn_corta_si_no_hay_vpn() {
        let p = Policy { vpn_only: true, ..policy() };
        assert!(forward(&render(&p, "ap", None, &[])).contains("\ndrop\n"));
        let t = render(&p, "ap", Some("wg0"), &[]);
        assert!(!forward(&t).contains("\ndrop\n"));
        assert!(t.contains("iifname \"ap\" oifname != \"wg0\" drop"));
        assert!(!forward(&render(&policy(), "ap", None, &[])).contains("\ndrop\n"));
        assert!(forward(&render(&Policy { allow_internet: false, ..policy() }, "ap", None, &[])).contains("\ndrop\n"));
    }
    #[test]
    fn sin_acceso_a_la_pc_quedan_dns_dhcp_y_proxy() {
        let t = render(&Policy { allow_pc: false, proxy: Some(1080), ..policy() }, "ap", None, &[]);
        let input = t.split("chain paso").next().unwrap();
        let at = |s: &str| input.find(s).unwrap_or_else(|| panic!("falta {s}"));
        assert!(at("dport 67 accept") < at("\ndrop\n") && at("th dport 53 accept") < at("\ndrop\n") && at("dport 1080 accept") < at("\ndrop\n"));
    }
    #[test]
    fn el_corte_va_antes_que_lo_ya_conectado() {
        let mac = [[0x3A, 0x11, 0x22, 0x33, 0x44, 0x55]];
        let t = render(&Policy { blocked: &mac, isolated: &[(mac[0], Ipv4Addr::new(192, 168, 137, 9))], ..policy() }, "ap", None, &[Ipv4Addr::new(192, 168, 137, 9)]);
        assert!(t.contains("set bloqueados { type ether_addr; elements = { 3A:11:22:33:44:55 } }"));
        assert!(t.contains("set aislados { type ether_addr; elements = { 3A:11:22:33:44:55 } }"));
        assert!(t.find("saddr @bloqueados drop").unwrap() < t.find("established").unwrap());
    }
}
