//! Punto de acceso con hostapd sobre una interfaz virtual propia (`dalewifi0`).
//! Si la tarjeta lo admite, la PC sigue conectada a su Wi-Fi mientras emite.
use crate::{
    lock,
    nat::run,
    net::AP,
    wlan::{self, Abilities, Radio},
    Res,
};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

const DIR: &str = "/run/dalewifi";
const CONF: &str = "/run/dalewifi/hostapd.conf";
const PID: &str = "/run/dalewifi/hostapd.pid";
/// Interfaz Wi-Fi que NetworkManager soltó para poder emitir con su tarjeta.
const BORROWED: &str = "/run/dalewifi/prestada";

pub struct SoftAp {
    child: Mutex<Child>,
    alive: Arc<AtomicBool>,
}

/// Dónde y cómo emitir.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    freq: u32,
    /// Canal de 80 MHz con 802.11ac. Si la tarjeta no puede, se prueba con el básico.
    wide: bool,
}

/// Orden en que se prueban los canales. `joined` es la frecuencia de la red a la que está conectada esa tarjeta.
fn plans(a: &Abilities, joined: Option<u32>, band: &str) -> Vec<Plan> {
    let mut f: Vec<u32> = vec![];
    match joined {
        // Con la mayoría de tarjetas solo se puede emitir en el canal de la conexión.
        Some(x) => f.push(x),
        None => {
            // Sin radares y con buena potencia en casi todos los países; después, los tres que no se pisan en 2,4 GHz.
            let five = [5180, 5200, 5220, 5240, 5745, 5765, 5785, 5805];
            let two = [2437, 2412, 2462];
            let want: Vec<u32> = match band {
                "2" => two.to_vec(),
                "5" => five.to_vec(),
                _ => two.into_iter().chain(five).collect(),
            };
            f.extend(want.into_iter().filter(|x| a.free.contains(x)).take(3));
        }
    }
    f.into_iter().flat_map(|freq| [true, false].into_iter().filter(move |w| !w || freq >= 5000).map(move |wide| Plan { freq, wide })).collect()
}

fn config(p: Plan, ssid: &str, pass: &str) -> Res<String> {
    let ch = wlan::channel_of(p.freq).ok_or("Canal Wi-Fi desconocido.")?;
    if p.freq >= 5955 {
        return Err("La PC está conectada a una red de 6 GHz, donde no se puede crear el hotspot. Conéctala a la de 5 o 2,4 GHz.".into());
    }
    // En hexadecimal: el nombre puede llevar emojis, comillas o espacios.
    let name: String = ssid.bytes().map(|b| format!("{b:02x}")).collect();
    let five = p.freq >= 5000;
    let mut t = format!(
        "interface={AP}\ndriver=nl80211\nssid2={name}\nutf8_ssid=1\nhw_mode={}\nchannel={ch}\n\
         ieee80211n=1\nwmm_enabled=1\nauth_algs=1\nwpa=2\nwpa_key_mgmt=WPA-PSK\nrsn_pairwise=CCMP\n{}={pass}\n",
        if five { "a" } else { "g" },
        // Al repetir una red cuya clave se guardó ya cifrada: 64 cifras hexadecimales.
        if pass.len() == 64 { "wpa_psk" } else { "wpa_passphrase" }
    );
    if p.wide {
        let base = if ch < 149 { 36 + (ch - 36) / 16 * 16 } else { 149 + (ch - 149) / 16 * 16 };
        let side = if (ch - base) / 4 % 2 == 0 { "HT40+" } else { "HT40-" };
        t += &format!("ht_capab=[{side}][SHORT-GI-20][SHORT-GI-40]\nieee80211ac=1\nvht_oper_chwidth=1\nvht_oper_centr_freq_seg0_idx={}\n", base + 6);
    }
    Ok(t)
}

/// Motivo comprensible a partir de lo que escribe hostapd.
fn explain(log: &str) -> String {
    let has = |s: &str| log.contains(s);
    if has("rfkill") {
        "El Wi-Fi está desactivado. Actívalo o quita el modo avión y vuelve a iniciar.".into()
    } else if has("DFS") || has("radar") || has("IEEE80211_CHAN_NO_IR") || has("not allowed for AP mode") || has("passive scan") {
        "En el canal de tu red Wi-Fi no se permite crear un hotspot. Conecta la PC a la banda de 2,4 GHz del router, o por cable.".into()
    } else if has("busy") || has("Failed to set beacon") || has("Could not set channel") {
        "La tarjeta Wi-Fi está ocupada. Detén cualquier otro hotspot y vuelve a iniciar.".into()
    } else {
        let last = log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("sin respuesta");
        format!("La tarjeta Wi-Fi no pudo crear el hotspot ({}).", last.trim())
    }
}

/// Tarjeta con la que emitir: antes la que está libre que la que usa la PC para conectarse.
fn choose() -> Res<(Radio, Abilities)> {
    let all: Vec<Radio> = wlan::radios().into_iter().filter(|r| r.dev != AP && matches!(r.kind.as_str(), "managed" | "station")).collect();
    if all.is_empty() {
        return Err("No se encontró ninguna tarjeta Wi-Fi.".into());
    }
    let mut able: Vec<(Radio, Abilities)> = all.into_iter().filter_map(|r| Some((r.clone(), wlan::abilities(&r.phy).ok()?))).filter(|x| x.1.ap).collect();
    able.sort_by_key(|(r, _)| r.freq.is_some());
    let (r, a) = able.into_iter().next().ok_or("La tarjeta Wi-Fi o su controlador no permiten crear un hotspot.")?;
    if r.freq.is_some() && !a.both {
        return Err("Esta tarjeta Wi-Fi no puede crear un hotspot mientras está conectada a una red. Conecta la PC por cable, o usa otra tarjeta Wi-Fi.".into());
    }
    Ok((r, a))
}

/// Dirección física para la interfaz virtual: siempre la misma y distinta de la que tiene la tarjeta.
fn own_mac(real: &str) -> String {
    let mut m = crate::net::parse_mac(real);
    m[0] = (m[0] | 2) ^ if m[0] & 2 != 0 { 4 } else { 0 };
    crate::net::fmt_mac(&m).to_lowercase()
}

impl SoftAp {
    /// `band`: "auto", "2" o "5". Conectada a una red con la misma tarjeta, manda el canal de esa red.
    pub fn start(ssid: &str, pass: &str, band: &str) -> Res<SoftAp> {
        clean();
        let (radio, a) = choose()?;
        fs::create_dir_all(DIR).map_err(|e| format!("{DIR}: {e}"))?;
        if radio.freq.is_none() {
            // Una tarjeta libre la usa NetworkManager para buscar redes, y cada búsqueda saca al hotspot de su canal:
            // medido, algún teléfono no llegaba a entrar. La suelta mientras el hotspot emite.
            let _ = fs::write(BORROWED, &radio.dev);
            let _ = run("nmcli", &["device", "set", &radio.dev, "managed", "no"]);
            let _ = run("ip", &["link", "set", &radio.dev, "down"]);
        }
        let real = fs::read_to_string(format!("/sys/class/net/{}/address", radio.dev)).unwrap_or_default();
        let made = run("iw", &["phy", &radio.phy, "interface", "add", AP, "type", "__ap", "addr", &own_mac(real.trim())]);
        if let Err(e) = made {
            clean();
            return Err(format!("La tarjeta Wi-Fi no permite añadir un hotspot: {e}"));
        }
        // El paquete ya lo configura; esto vale para una instalación a mano.
        let _ = run("nmcli", &["device", "set", AP, "managed", "no"]);
        let mut why = "En esa banda no hay canales permitidos. Elige otra en Ajustes del hotspot.".to_string();
        for p in plans(&a, radio.freq, band) {
            match Self::launch(&config(p, ssid, pass)?) {
                Ok(ap) => return Ok(ap),
                Err(e) => why = e,
            }
        }
        clean();
        Err(why)
    }

    fn launch(conf: &str) -> Res<SoftAp> {
        let fail = |e: std::io::Error| match e.kind() {
            std::io::ErrorKind::NotFound => "Falta el programa hostapd. Instálalo con el gestor de paquetes.".to_string(),
            _ => format!("hostapd: {e}"),
        };
        let _ = fs::remove_file(CONF);
        // Lleva la contraseña: solo puede leerlo root.
        fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(CONF).and_then(|mut f| f.write_all(conf.as_bytes())).map_err(fail)?;
        let mut child = Command::new("hostapd")
            .arg(CONF)
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(fail)?;
        let _ = fs::write(PID, child.id().to_string());
        let out = BufReader::new(child.stdout.take().expect("salida capturada"));
        let alive = Arc::new(AtomicBool::new(true));
        let (tx, rx) = mpsc::channel();
        let flag = alive.clone();
        std::thread::spawn(move || {
            let mut log = String::new();
            let mut ready = false;
            for l in out.lines().map_while(Result::ok) {
                if l.contains("AP-ENABLED") {
                    ready = true;
                    let _ = tx.send(Ok(()));
                } else if l.contains("AP-DISABLED") || l.contains("INTERFACE-DISABLED") {
                    flag.store(false, Relaxed);
                }
                if !ready && log.len() < 16_384 {
                    log += &l;
                    log.push('\n');
                }
            }
            flag.store(false, Relaxed);
            let _ = tx.send(Err(explain(&log)));
        });
        let ap = SoftAp { child: Mutex::new(child), alive };
        match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(())) => {
                let _ = fs::remove_file(CONF);
                Ok(ap)
            }
            Ok(Err(e)) => {
                ap.kill();
                Err(e)
            }
            Err(_) => {
                ap.kill();
                Err("La tarjeta Wi-Fi no respondió a tiempo.".into())
            }
        }
    }

    fn kill(&self) {
        let mut c = lock(&self.child);
        // Con SIGTERM hostapd despide a los dispositivos, que así cambian antes de red.
        unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
        for _ in 0..20 {
            if !matches!(c.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = c.kill();
        let _ = c.wait();
    }

    /// Dispositivos asociados al Wi-Fi. El que no aparece, no está.
    pub fn stations(&self) -> HashMap<String, bool> {
        run("iw", &["dev", AP, "station", "dump"]).map(|t| stations(&t)).unwrap_or_default()
    }

    pub fn running(&self) -> bool {
        self.alive.load(Relaxed)
    }
}

fn stations(t: &str) -> HashMap<String, bool> {
    let mut out = HashMap::new();
    let mut mac = String::new();
    for l in t.lines() {
        if let Some(m) = l.strip_prefix("Station ") {
            mac = m.split(' ').next().unwrap_or_default().to_ascii_uppercase();
            out.insert(mac.clone(), true);
        } else if l.trim_start().starts_with("authorized:") && l.ends_with("no") {
            // Todavía no ha demostrado que sabe la contraseña.
            out.insert(mac.clone(), false);
        }
    }
    out
}

impl Drop for SoftAp {
    fn drop(&mut self) {
        self.kill();
        clean();
    }
}

/// Quita lo que haya de una vez anterior: el proceso, la interfaz y la tarjeta prestada.
pub fn clean() {
    if let Some(pid) = fs::read_to_string(PID).ok().and_then(|p| p.trim().parse::<i32>().ok()) {
        if fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "hostapd") {
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
    }
    let _ = fs::remove_file(PID);
    let _ = fs::remove_file(CONF);
    if Path::new("/sys/class/net").join(AP).exists() {
        let _ = run("iw", &["dev", AP, "del"]);
    }
    if let Ok(d) = fs::read_to_string(BORROWED) {
        let _ = run("nmcli", &["device", "set", &d, "managed", "yes"]);
        let _ = fs::remove_file(BORROWED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all() -> Abilities {
        Abilities { ap: true, both: true, free: vec![2412, 2437, 2462, 5180, 5200] }
    }
    #[test]
    fn conectada_se_usa_su_canal() {
        assert_eq!(plans(&all(), Some(5180), "2"), [Plan { freq: 5180, wide: true }, Plan { freq: 5180, wide: false }]);
        assert_eq!(plans(&all(), None, "auto")[0], Plan { freq: 2437, wide: false });
        assert_eq!(plans(&all(), None, "5")[0], Plan { freq: 5180, wide: true });
        assert!(plans(&Abilities { free: vec![2437], ..all() }, None, "5").is_empty());
    }
    #[test]
    fn la_configuracion_admite_cualquier_nombre() {
        let t = config(Plan { freq: 5220, wide: true }, "Casa 😀\n", "ejemplo 2345").unwrap();
        assert!(t.contains("ssid2=4361736120f09f98800a\n") && t.contains("wpa_passphrase=ejemplo 2345\n"));
        assert!(t.contains("channel=44\n") && t.contains("[HT40+]") && t.contains("seg0_idx=42\n"));
        assert!(config(Plan { freq: 5785, wide: true }, "a", "12345678").unwrap().contains("seg0_idx=155\n"));
        assert!(config(Plan { freq: 5975, wide: false }, "a", "12345678").is_err());
    }
    #[test]
    fn la_direccion_propia_es_distinta() {
        assert_eq!(own_mac("3c:52:82:11:22:33"), "3e:52:82:11:22:33");
        assert_eq!(own_mac("02:00:00:00:00:00"), "06:00:00:00:00:00");
    }
    #[test]
    fn solo_cuenta_a_quien_sabe_la_clave() {
        let s = stations("Station 3a:11:22:33:44:55 (on dalewifi0)\n\tauthorized:\tyes\nStation b0:11:22:33:44:55 (on dalewifi0)\n\tauthorized:\tno\n");
        assert!(s["3A:11:22:33:44:55"] && !s["B0:11:22:33:44:55"]);
    }
}
