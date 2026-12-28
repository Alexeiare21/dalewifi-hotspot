use crate::Res;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, net::Ipv4Addr, path::PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Hotspot,
    Wired,
    Repeater,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Device {
    pub name: String,
    pub hostname: String,
    pub blocked: bool,
    pub fixed_ip: Option<Ipv4Addr>,
    pub last_seen: u64,
    pub down: u64,
    pub up: u64,
    /// Con el límite apagado se conservan las velocidades elegidas.
    pub limited: bool,
    /// kbps; 0 es sin límite.
    pub limit_down: u32,
    pub limit_up: u32,
    pub priority: bool,
    /// Sin acceso a la PC ni a la red local; solo internet.
    pub isolated: bool,
}

impl Device {
    /// Límites vigentes en bytes por segundo; 0 es sin límite.
    pub fn limits(&self) -> (u64, u64) {
        let f = |k: u32| if self.limited { k as u64 * 125 } else { 0 };
        (f(self.limit_down), f(self.limit_up))
    }

    pub fn edit(&mut self, e: DeviceEdit) -> Res<()> {
        let ip = e.fixed_ip.trim();
        self.fixed_ip = if ip.is_empty() { None } else { Some(ip.parse().map_err(|_| format!("{ip} no es una dirección IP válida."))?) };
        self.name = e.name.trim().chars().take(40).collect();
        self.blocked = e.blocked;
        self.limited = e.limited && (e.limit_down > 0 || e.limit_up > 0);
        self.limit_down = e.limit_down;
        self.limit_up = e.limit_up;
        self.priority = e.priority;
        self.isolated = e.isolated;
        Ok(())
    }
}

/// Lo que se puede cambiar de un dispositivo desde la interfaz.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct DeviceEdit {
    pub name: String,
    pub blocked: bool,
    pub fixed_ip: String,
    pub limited: bool,
    pub limit_down: u32,
    pub limit_up: u32,
    pub priority: bool,
    pub isolated: bool,
}

/// 1000 Mbps en kbps.
pub const MAX_LIMIT: u32 = 1_000_000;
/// Por debajo, el móvil ni siquiera mantiene la conexión.
pub const MIN_LIMIT: u32 = 64;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Member {
    pub id: String,
    pub weight: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    /// "auto", "none" o el identificador de un adaptador.
    pub source: String,
    pub ssid: String,
    pub password: String,
    /// "auto", "2" o "5". Solo en Linux: Wi-Fi Direct no deja elegirla.
    pub band: String,
    pub wired_adapter: String,
    pub repeater_same_name: bool,
    pub allow_internet: bool,
    /// Conectarse a los programas de la PC y, con el combinador, a su red local.
    pub allow_lan: bool,
    pub adblock: bool,
    /// Corta internet a los dispositivos si la salida deja de ser una VPN.
    pub vpn_only: bool,
    pub dns: String,
    pub dns_custom: String,
    pub custom_range: bool,
    /// Los tres primeros octetos, siempre /24.
    pub subnet: String,
    pub metered: bool,
    pub start_on_launch: bool,
    pub autostart: bool,
    pub prevent_sleep: bool,
    /// Quita el ahorro de energía del Wi-Fi mientras el hotspot está activo.
    pub wifi_full_power: bool,
    /// Apaga la red si la PC pierde internet y la enciende al volver.
    pub pause_offline: bool,
    /// Avisos del sistema.
    pub notify: bool,
    pub theme: String,
    pub combine: bool,
    pub combine_port: u16,
    pub members: Vec<Member>,
    pub devices: BTreeMap<String, Device>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::Hotspot,
            source: "auto".into(),
            ssid: "DaleWifi".into(),
            password: random_password(),
            band: "auto".into(),
            wired_adapter: String::new(),
            repeater_same_name: false,
            allow_internet: true,
            allow_lan: true,
            adblock: false,
            vpn_only: false,
            dns: "auto".into(),
            dns_custom: String::new(),
            custom_range: false,
            subnet: "192.168.137".into(),
            metered: false,
            start_on_launch: false,
            autostart: false,
            prevent_sleep: true,
            wifi_full_power: true,
            pause_offline: false,
            notify: true,
            theme: "system".into(),
            combine: false,
            combine_port: 1080,
            members: vec![],
            devices: BTreeMap::new(),
        }
    }
}

/// Contraseña inicial distinta en cada instalación. `RandomState` toma su semilla del sistema.
pub fn random_password() -> String {
    use std::hash::{BuildHasher, Hasher};
    const ABC: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    (0..12)
        .map(|_| {
            let r = std::collections::hash_map::RandomState::new().build_hasher().finish();
            ABC[(r % ABC.len() as u64) as usize] as char
        })
        .collect()
}

impl Config {
    /// La pone systemd con `StateDirectory`. Solo puede leerla root: guarda la contraseña.
    #[cfg(target_os = "linux")]
    pub fn dir() -> PathBuf {
        std::env::var_os("STATE_DIRECTORY").map_or_else(|| "/var/lib/dalewifi".into(), PathBuf::from)
    }

    #[cfg(windows)]
    pub fn dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        base.join("DaleWifi")
    }

    pub fn load() -> Config {
        let path = Self::dir().join("config.json");
        match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| {
                // Se conserva el archivo dañado en vez de pisarlo en el próximo guardado.
                let _ = std::fs::rename(&path, path.with_extension("dañado.json"));
                Config::default()
            }),
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self) -> Res<()> {
        let dir = Self::dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let tmp = dir.join("config.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        #[cfg(target_os = "linux")]
        let _ = std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o600));
        std::fs::rename(&tmp, dir.join("config.json")).map_err(|e| format!("No se pudo guardar la configuración: {e}"))
    }

    pub fn validate(&self) -> Res<()> {
        if self.mode == Mode::Hotspot {
            valid_ssid(&self.ssid)?;
            valid_password(&self.password)?;
        }
        if self.custom_range {
            self.subnet_base()?;
        }
        if self.dns == "custom" && parse_ips(&self.dns_custom).is_empty() {
            return Err("Escribe al menos una dirección DNS válida, por ejemplo 1.1.1.1.".into());
        }
        if self.combine && self.combine_port < 1024 {
            return Err("El puerto del proxy debe estar entre 1024 y 65535.".into());
        }
        for l in self.devices.values().flat_map(|d| [d.limit_down, d.limit_up]) {
            if l != 0 && !(MIN_LIMIT..=MAX_LIMIT).contains(&l) {
                return Err("El límite debe estar entre 64 kbps y 1000 Mbps.".into());
            }
        }
        let base = self.gateway().octets();
        let mut seen = std::collections::HashSet::new();
        for ip in self.devices.values().filter_map(|d| d.fixed_ip) {
            let o = ip.octets();
            if o[..3] != base[..3] || o[3] < 3 || o[3] == 255 {
                return Err(format!("La IP fija {ip} no pertenece a la red {}.{}.{}.x.", base[0], base[1], base[2]));
            }
            if !seen.insert(ip) {
                return Err(format!("La IP fija {ip} está asignada a dos dispositivos."));
            }
        }
        Ok(())
    }

    fn subnet_base(&self) -> Res<[u8; 3]> {
        let ip: Ipv4Addr =
            format!("{}.1", self.subnet).parse().map_err(|_| "El rango debe tener la forma 192.168.50".to_string())?;
        if !ip.is_private() {
            return Err("Usa un rango privado: 10.x.x, 172.16-31.x o 192.168.x.".into());
        }
        let o = ip.octets();
        Ok([o[0], o[1], o[2]])
    }

    /// IP de la PC dentro del hotspot.
    pub fn gateway(&self) -> Ipv4Addr {
        let [a, b, c] = if self.custom_range { self.subnet_base().unwrap_or([192, 168, 137]) } else { [192, 168, 137] };
        // Windows ya ocupa .1 con su propio DHCP en esa red; el de la app usa .2 para no chocar.
        let shared = cfg!(windows) && [a, b, c] == [192, 168, 137] && self.mode != Mode::Wired && self.needs_own_dhcp();
        Ipv4Addr::new(a, b, c, if shared { 2 } else { 1 })
    }

    /// El DHCP de Windows entrega dirección y router, pero ningún DNS: el móvil se conecta y no abre nada.
    /// Solo sirve cuando no se comparte internet. Tampoco admite rango, IP fijas ni aviso de datos limitados.
    pub fn needs_own_dhcp(&self) -> bool {
        cfg!(target_os = "linux") || self.source != "none" || self.custom_range || self.metered || self.mode == Mode::Wired || self.devices.values().any(|d| d.fixed_ip.is_some())
    }

    /// Servidores DNS elegidos, o `None` si se usan los de la PC.
    pub fn dns_servers(&self) -> Option<Vec<Ipv4Addr>> {
        let s = match self.dns.as_str() {
            "cloudflare" => "1.1.1.1 1.0.0.1",
            "family" => "1.1.1.3 1.0.0.3",
            "google" => "8.8.8.8 8.8.4.4",
            "quad9" => "9.9.9.9 149.112.112.112",
            "opendns" => "208.67.222.222 208.67.220.220",
            "custom" => &self.dns_custom,
            _ => return None,
        };
        Some(parse_ips(s))
    }
}

pub fn parse_ips(s: &str) -> Vec<Ipv4Addr> {
    s.split([' ', ',', ';']).filter_map(|p| p.trim().parse().ok()).collect()
}

pub fn valid_ssid(s: &str) -> Res<()> {
    match s.len() {
        0 => Err("Escribe un nombre para el hotspot.".into()),
        1..=32 => Ok(()),
        n => Err(format!("El nombre ocupa {n} bytes y el máximo es 32. Los emojis ocupan 4 cada uno.")),
    }
}

pub fn valid_password(p: &str) -> Res<()> {
    if !(8..=63).contains(&p.len()) {
        return Err("La contraseña debe tener entre 8 y 63 caracteres.".into());
    }
    if !p.bytes().all(|b| (32..127).contains(&b)) {
        return Err("La contraseña solo admite letras sin tilde, números y símbolos.".into());
    }
    Ok(())
}

/// Contenido del código QR que entienden las cámaras de Android e iOS.
pub fn wifi_uri(ssid: &str, pass: &str) -> String {
    let esc = |s: &str| {
        s.chars().fold(String::new(), |mut o, c| {
            if "\\;,:\"".contains(c) {
                o.push('\\');
            }
            o.push(c);
            o
        })
    };
    format!("WIFI:T:WPA;S:{};P:{};;", esc(ssid), esc(pass))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valida_nombre_y_clave() {
        assert!(valid_ssid("Casa 😀").is_ok());
        assert!(valid_ssid(&"😀".repeat(9)).is_err());
        assert!(valid_ssid("").is_err());
        assert!(valid_password("1234567").is_err());
        assert!(valid_password("contraseña").is_err());
        assert!(valid_password("12345678").is_ok());
        assert!(valid_password(&Config::default().password).is_ok());
    }
    #[test]
    fn qr_escapa_caracteres() {
        assert_eq!(wifi_uri("a;b", "x:\"y\\"), "WIFI:T:WPA;S:a\\;b;P:x\\:\\\"y\\\\;;");
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn en_linux_siempre_hay_dhcp_propio() {
        let c = Config { source: "none".into(), ..Default::default() };
        assert!(c.needs_own_dhcp());
        assert_eq!(c.gateway(), Ipv4Addr::new(192, 168, 137, 1));
    }
    #[test]
    #[cfg(windows)]
    fn compartir_internet_usa_dhcp_propio() {
        let c = Config::default();
        assert!(c.needs_own_dhcp());
        assert_eq!(c.gateway(), Ipv4Addr::new(192, 168, 137, 2));
        let c = Config { source: "none".into(), ..c };
        assert!(!c.needs_own_dhcp());
        assert_eq!(c.gateway(), Ipv4Addr::new(192, 168, 137, 1));
    }
    #[test]
    fn limites_de_dispositivo() {
        let d = Device { limited: true, limit_down: 10_000, limit_up: 200, ..Default::default() };
        assert_eq!(d.limits(), (1_250_000, 25_000));
        assert_eq!(Device { limited: false, ..d.clone() }.limits(), (0, 0));
        let mut c = Config::default();
        c.devices.insert("a".into(), d);
        assert!(c.validate().is_ok());
        c.devices.get_mut("a").unwrap().limit_up = 5;
        assert!(c.validate().is_err());
    }
    #[test]
    fn rango_e_ip_fija() {
        let mut c = Config { custom_range: true, subnet: "192.168.50".into(), ..Default::default() };
        assert_eq!(c.gateway(), Ipv4Addr::new(192, 168, 50, 1));
        assert!(c.validate().is_ok());
        c.devices.insert("a".into(), Device { fixed_ip: Some(Ipv4Addr::new(192, 168, 137, 5)), ..Default::default() });
        assert!(c.validate().is_err());
        c.devices.clear();
        c.subnet = "8.8.8".into();
        assert!(c.validate().is_err());
    }
}
