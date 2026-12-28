//! Qué merece un aviso y cómo se muestra en Windows. En Linux los muestra la ventana.
use crate::engine::{State, Status};
use std::collections::HashMap;
#[cfg(windows)]
pub use toast::{register, show};

/// Un móvil en reposo se va y vuelve a cada rato; solo se avisa si llevaba este tiempo fuera.
const AWAY: u64 = 600;

#[derive(PartialEq, Debug, Clone)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// Lo que hace falta del estado para decidir los avisos.
struct View<'a> {
    state: State,
    error: Option<&'a str>,
    vpn: bool,
    cut: bool,
    sharing: bool,
    egress: Option<&'a str>,
    /// Dirección física y nombre.
    clients: Vec<(&'a str, &'a str)>,
}

#[derive(Default)]
pub struct Watch {
    last: Option<(State, bool)>,
    seen: HashMap<String, u64>,
}

impl Watch {
    pub fn update(&mut self, s: &Status, now: u64) -> Vec<Notice> {
        self.step(
            &View {
                state: s.state,
                error: s.error.as_deref(),
                vpn: s.protected,
                cut: s.cut,
                sharing: s.sharing,
                egress: s.egress.as_ref().map(|e| e.name.as_str()),
                clients: s.clients.iter().filter(|c| !c.blocked).map(|c| (c.mac.as_str(), c.name.as_str())).collect(),
            },
            now,
        )
    }

    fn step(&mut self, v: &View, now: u64) -> Vec<Notice> {
        let mut out = vec![];
        let mut say = |t: &str, b: String| out.push(Notice { title: t.into(), body: b });
        // Iniciando y deteniendo son de paso.
        if matches!(v.state, State::Starting | State::Stopping) {
            return out;
        }
        match (self.last, v.state) {
            (Some((State::Running, _)), State::Stopped) => {
                say("El hotspot se ha detenido", v.error.unwrap_or("Los dispositivos ya no tienen conexión.").into())
            }
            (Some((State::Running, _)), State::Paused) => {
                say("Hotspot en pausa", "La PC se quedó sin internet. Se reanudará solo al volver la conexión.".into())
            }
            (Some((State::Paused, _)), State::Running) => say("Hotspot reanudado", "La PC vuelve a tener internet.".into()),
            (Some((State::Running, true)), State::Running) if !v.vpn && v.sharing => {
                if v.cut {
                    say("Se cayó la VPN", "Internet está cortado para los dispositivos hasta que vuelva.".into())
                } else if let Some(e) = v.egress {
                    say("El hotspot ya no va por la VPN", format!("Los dispositivos salen por {e}, sin protección."))
                }
            }
            _ => {}
        }
        for (mac, name) in &v.clients {
            if self.seen.insert(mac.to_string(), now).is_none_or(|t| now.saturating_sub(t) > AWAY) {
                say("Dispositivo conectado", name.to_string());
            }
        }
        self.last = Some((v.state, v.vpn));
        out
    }
}

#[cfg(windows)]
mod toast {
    use super::Notice;
    use crate::Res;
    use windows::{
        core::{w, Interface, HSTRING},
        Data::Xml::Dom::{XmlDocument, XmlElement},
        Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ},
        UI::Notifications::*,
    };

    const ID: &str = "DaleWifi.Hotspot";

    fn logo() -> std::path::PathBuf {
        crate::config::Config::dir().join("icono.png")
    }

    /// Da nombre e icono a los avisos. Windows no los muestra si no conoce la aplicación.
    pub fn register(icon: &[u8]) -> Res<()> {
        std::fs::create_dir_all(crate::config::Config::dir()).map_err(|e| e.to_string())?;
        let png = logo();
        std::fs::write(&png, icon).map_err(|e| e.to_string())?;
        let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{ID}"));
        let set = |name, v: &str| {
            let v: Vec<u16> = v.encode_utf16().chain([0]).collect();
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, name, REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2) }.ok().map_err(|e| e.message())
        };
        set(w!("DisplayName"), "DaleWifi Hotspot")?;
        set(w!("IconUri"), &png.display().to_string())
    }

    /// Tarjeta con el logo a la izquierda, un título y una línea de texto.
    const CARD: &str = r#"<toast><visual><binding template="ToastGeneric"><image placement="appLogoOverride" src="" alt="DaleWifi Hotspot"/><text/><text/></binding></visual></toast>"#;

    pub fn show(n: &Notice) -> Res<()> {
        let go = || -> windows::core::Result<()> {
            let xml = XmlDocument::new()?;
            xml.LoadXml(&HSTRING::from(CARD))?;
            let image: XmlElement = xml.GetElementsByTagName(&HSTRING::from("image"))?.Item(0)?.cast()?;
            image.SetAttribute(&HSTRING::from("src"), &HSTRING::from(logo().display().to_string()))?;
            let text = xml.GetElementsByTagName(&HSTRING::from("text"))?;
            // Como nodos de texto: el nombre lo pone el dispositivo y no puede colar etiquetas.
            for (i, t) in [&n.title, &n.body].into_iter().enumerate() {
                text.Item(i as u32)?.AppendChild(&xml.CreateTextNode(&HSTRING::from(t.as_str()))?)?;
            }
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID))?.Show(&ToastNotification::CreateToastNotification(&xml)?)
        };
        go().map_err(|e| format!("Avisos de Windows: {}", e.message()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(state: State) -> View<'static> {
        View { state, error: None, vpn: true, cut: false, sharing: true, egress: Some("Wi-Fi"), clients: vec![] }
    }
    fn titles(l: Vec<Notice>) -> Vec<String> {
        l.into_iter().map(|n| n.title).collect()
    }
    #[test]
    fn avisa_una_vez_por_dispositivo() {
        let mut w = Watch::default();
        let on = || View { clients: vec![("A", "Móvil")], ..v(State::Running) };
        assert!(w.step(&v(State::Running), 0).is_empty());
        assert_eq!(titles(w.step(&on(), 10)), ["Dispositivo conectado"]);
        assert!(w.step(&on(), 13).is_empty());
        w.step(&v(State::Running), 50);
        assert!(w.step(&on(), 200).is_empty());
        assert_eq!(w.step(&on(), 900).len(), 1);
    }
    #[test]
    fn avisa_de_vpn_pausa_y_parada() {
        let mut w = Watch::default();
        assert!(w.step(&v(State::Stopped), 0).is_empty());
        assert!(w.step(&v(State::Running), 0).is_empty());
        assert_eq!(titles(w.step(&View { vpn: false, cut: true, ..v(State::Running) }, 0)), ["Se cayó la VPN"]);
        assert!(w.step(&View { vpn: false, cut: true, ..v(State::Running) }, 0).is_empty());
        assert_eq!(titles(w.step(&v(State::Paused), 0)), ["Hotspot en pausa"]);
        // Un intento fallido de reanudar no repite el aviso.
        assert!(w.step(&v(State::Starting), 0).is_empty());
        assert!(w.step(&v(State::Paused), 0).is_empty());
        assert_eq!(titles(w.step(&v(State::Running), 0)), ["Hotspot reanudado"]);
        assert_eq!(titles(w.step(&View { error: Some("x"), ..v(State::Stopped) }, 0)), ["El hotspot se ha detenido"]);
    }
}
