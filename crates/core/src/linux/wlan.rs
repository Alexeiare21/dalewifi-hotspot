//! Datos del Wi-Fi: con `iw` lo que hace la tarjeta y con NetworkManager la clave de la red actual.
use crate::{nat::run, net, Res};

/// Una interfaz de `iw dev`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Radio {
    pub phy: String,
    pub dev: String,
    pub kind: String,
    /// Frecuencia y ancho en MHz, y centro del canal. Solo si está conectada o emitiendo.
    pub freq: Option<u32>,
    pub width: u32,
    pub center: u32,
}

fn parse(t: &str) -> Vec<Radio> {
    let mut out: Vec<Radio> = vec![];
    let mut phy = String::new();
    for l in t.lines() {
        let l = l.trim();
        if let Some(n) = l.strip_prefix("phy#") {
            phy = format!("phy{n}");
        } else if let Some(d) = l.strip_prefix("Interface ") {
            out.push(Radio { phy: phy.clone(), dev: d.into(), ..Default::default() });
        } else if let Some(r) = out.last_mut() {
            if let Some(k) = l.strip_prefix("type ") {
                r.kind = k.into();
            } else if l.starts_with("channel ") {
                // channel 36 (5180 MHz), width: 80 MHz, center1: 5210 MHz
                let num = |after: &str| l.split_once(after).and_then(|x| x.1.trim().split([' ', '.']).next()?.parse().ok());
                r.freq = num("(");
                r.width = num("width:").unwrap_or(20);
                r.center = num("center1:").or(r.freq).unwrap_or(0);
            }
        }
    }
    out
}

pub fn radios() -> Vec<Radio> {
    run("iw", &["dev"]).map(|t| parse(&t)).unwrap_or_default()
}

/// Wi-Fi con el que la PC está conectada a una red.
pub fn connected() -> Option<Radio> {
    radios().into_iter().find(|r| r.kind == "managed" && r.freq.is_some())
}

pub fn channel_of(freq: u32) -> Option<u32> {
    Some(match freq {
        2484 => 14,
        2412..=2472 => (freq - 2407) / 5,
        5000..=5895 => (freq - 5000) / 5,
        5955.. => (freq - 5950) / 5,
        _ => return None,
    })
}

/// Canal del hotspot si está emitiendo; si no, el de la conexión de la PC.
pub fn channel() -> Option<u32> {
    let l = radios();
    let r = l.iter().find(|r| r.dev == net::AP).or_else(|| l.iter().find(|r| r.kind == "managed" && r.freq.is_some()))?;
    channel_of(r.freq?)
}

/// Lo que admite una tarjeta, según `iw phy`.
#[derive(Debug, PartialEq)]
pub struct Abilities {
    pub ap: bool,
    /// Puede emitir mientras está conectada a otra red.
    pub both: bool,
    /// Frecuencias en las que puede emitir sin esperar a comprobar si hay radares.
    pub free: Vec<u32>,
}

fn abilities_of(t: &str) -> Abilities {
    let section = |title: &str| {
        let mut on = false;
        t.lines()
            .filter(move |l| {
                let s = l.trim();
                if s.starts_with(title) {
                    on = true;
                    return false;
                }
                on &= s.starts_with('*') || s.starts_with("total") || s.starts_with('#');
                on
            })
            .map(str::trim)
            .collect::<Vec<_>>()
    };
    let ap = section("Supported interface modes:").contains(&"* AP");
    // Cada combinación empieza por «*» y puede seguir en más líneas.
    let mut combos: Vec<String> = vec![];
    for l in section("valid interface combinations:") {
        match l.strip_prefix('*') {
            Some(l) => combos.push(l.to_string()),
            None => combos.iter_mut().last().unwrap_or(&mut String::new()).push_str(l),
        }
    }
    let both = combos.iter().any(|c| {
        let groups: Vec<(Vec<&str>, u32)> = c
            .split("#{")
            .skip(1)
            .filter_map(|g| {
                let (names, rest) = g.split_once('}')?;
                let n = rest.trim().strip_prefix("<=")?.trim().split([',', ' ']).next()?.parse().ok()?;
                Some((names.split(',').map(str::trim).collect(), n))
            })
            .collect();
        let total: u32 = c.split_once("total <=").and_then(|x| x.1.trim().split([',', ' ']).next()?.parse().ok()).unwrap_or(1);
        total >= 2
            && groups.iter().enumerate().any(|(i, a)| {
                a.0.contains(&"managed") && groups.iter().enumerate().any(|(j, b)| b.0.contains(&"AP") && (i != j || a.1 >= 2))
            })
    });
    // * 5180.0 MHz [36] (23.0 dBm) (no IR)
    let free = t
        .lines()
        .map(str::trim)
        .filter(|l| l.contains(" MHz [") && !["disabled", "no IR", "radar"].iter().any(|x| l.contains(x)))
        .filter_map(|l| l.trim_start_matches('*').trim().split([' ', '.']).next()?.parse().ok())
        .collect();
    Abilities { ap, both, free }
}

pub fn abilities(phy: &str) -> Res<Abilities> {
    run("iw", &["phy", phy, "info"]).map(|t| abilities_of(&t)).map_err(|e| format!("No se pudo consultar la tarjeta Wi-Fi: {e}"))
}

/// Nombre y clave de la red actual, para el modo repetidor.
pub fn current_credentials() -> Res<(String, String)> {
    let r = connected().ok_or("Conecta la PC a la red Wi-Fi que quieres repetir.")?;
    let ask = |args: &[&str]| run("nmcli", args).map_err(|e| format!("NetworkManager no dio los datos de la red Wi-Fi: {e}"));
    let id = ask(&["-g", "GENERAL.CON-UUID", "device", "show", &r.dev])?;
    let field = |f: &str| ask(&["-s", "-e", "no", "-g", f, "connection", "show", &id]);
    let ssid = field("802-11-wireless.ssid")?;
    let key = field("802-11-wireless-security.psk")?;
    if ssid.is_empty() {
        return Err("La red Wi-Fi actual no tiene nombre.".into());
    }
    if key.is_empty() {
        let kind = field("802-11-wireless-security.key-mgmt")?;
        return Err(if kind.contains("psk") || kind.contains("sae") {
            "La clave está guardada solo para tu usuario. En los ajustes de esa red Wi-Fi, marca que esté disponible para todos los usuarios.".into()
        } else {
            "Esta red no usa contraseña (abierta o empresarial). Usa el modo Hotspot en su lugar.".to_string()
        });
    }
    Ok((ssid, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lee_las_interfaces() {
        let l = parse("phy#1\n\tInterface dalewifi0\n\t\ttype AP\n\t\tchannel 6 (2437 MHz), width: 20 MHz, center1: 2437 MHz\nphy#0\n\tUnnamed/non-netdev interface\n\t\ttype P2P-device\n\tInterface wlan0\n\t\tssid Casa\n\t\ttype managed\n\t\tchannel 36 (5180 MHz), width: 80 MHz, center1: 5210 MHz\n");
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].phy.as_str(), l[0].freq), ("phy1", Some(2437)));
        assert_eq!(l[1], Radio { phy: "phy0".into(), dev: "wlan0".into(), kind: "managed".into(), freq: Some(5180), width: 80, center: 5210 });
        assert_eq!((channel_of(5180), channel_of(2437), channel_of(2484)), (Some(36), Some(6), Some(14)));
    }
    #[test]
    fn sabe_si_puede_emitir_y_estar_conectada() {
        let t = |combo: &str| format!("Wiphy phy0\n\tSupported interface modes:\n\t\t * managed\n\t\t * AP\n\t\t * monitor\n\tBand 1:\n\t\tFrequencies:\n\t\t\t* 2437.0 MHz [6] (20.0 dBm)\n\t\t\t* 5180.0 MHz [36] (23.0 dBm) (no IR)\n\t\t\t* 5260 MHz [52] (disabled)\n\t\t\t* 5745 MHz [149] (30.0 dBm)\n\tvalid interface combinations:\n{combo}\n\tHT Capability overrides:\n");
        let a = abilities_of(&t("\t\t * #{ managed } <= 1, #{ AP, P2P-client, P2P-GO } <= 1,\n\t\t   total <= 3, #channels <= 2"));
        assert_eq!(a, Abilities { ap: true, both: true, free: vec![2437, 5745] });
        assert!(abilities_of(&t("\t\t * #{ managed, AP } <= 2, total <= 2, #channels <= 1")).both);
        assert!(!abilities_of(&t("\t\t * #{ managed, AP } <= 1, #{ P2P-device } <= 1, total <= 2, #channels <= 1")).both);
        assert!(!abilities_of(&t("\t\t * #{ managed } <= 2, total <= 2, #channels <= 1")).both);
        assert!(!abilities_of("Supported interface modes:\n\t * managed\n\t * AP/VLAN\n").ap);
    }
}
