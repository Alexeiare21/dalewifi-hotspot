//! Conversación entre la ventana, que corre con el usuario, y el servicio, que corre como root.
//! Un mensaje JSON por línea en cada sentido, por un socket local.
use crate::{
    config::{Config, DeviceEdit},
    engine::{State, Status},
    lock, Res,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
    time::Duration,
};

pub const SOCKET: &str = "/run/dalewifi.sock";

#[derive(Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Status,
    Config,
    Save { config: Box<Config>, devices: BTreeMap<String, DeviceEdit> },
    Start,
    Stop,
    UpdateDevice { mac: String, device: DeviceEdit },
    ForgetDevice { mac: String },
    Qr,
    UpdateAds,
    Report { version: String },
    Log { text: String },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Ok(serde_json::Value),
    Error(String),
}

/// Las mismas funciones que el motor, pedidas al servicio.
#[derive(Default)]
pub struct Engine {
    /// Conexiones libres. Cada petición usa una, para que iniciar no retrase la lectura del estado.
    idle: Mutex<Vec<BufReader<UnixStream>>>,
}

fn connect() -> io::Result<BufReader<UnixStream>> {
    let path = std::env::var("DALEWIFI_SOCKET").unwrap_or_else(|_| SOCKET.into());
    let s = UnixStream::connect(path)?;
    s.set_read_timeout(Some(Duration::from_secs(120)))?;
    Ok(BufReader::new(s))
}

fn exchange(c: &mut BufReader<UnixStream>, line: &str) -> io::Result<String> {
    c.get_mut().write_all(line.as_bytes())?;
    let mut r = String::new();
    match c.read_line(&mut r)? {
        0 => Err(io::ErrorKind::UnexpectedEof.into()),
        _ => Ok(r),
    }
}

impl Engine {
    pub fn new() -> Arc<Engine> {
        Default::default()
    }

    fn ask<T: DeserializeOwned>(&self, r: Request) -> Res<T> {
        let line = serde_json::to_string(&r).map_err(|e| e.to_string())? + "\n";
        let old = lock(&self.idle).pop();
        // Una conexión guardada pudo cerrarse, por ejemplo al actualizar el servicio: se repite con otra nueva.
        let done = old.and_then(|mut c| exchange(&mut c, &line).ok().map(|r| (c, r)));
        let (c, reply) = match done {
            Some(x) => x,
            None => {
                let mut c = connect().map_err(|e| match e.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                        "El servicio de DaleWifi no está en marcha. Actívalo con: sudo systemctl enable --now dalewifi.socket".to_string()
                    }
                    _ => format!("No se pudo hablar con el servicio de DaleWifi: {e}"),
                })?;
                let r = exchange(&mut c, &line).map_err(|e| format!("El servicio de DaleWifi no respondió: {e}"))?;
                (c, r)
            }
        };
        match serde_json::from_str(&reply).map_err(|e| format!("Respuesta desconocida del servicio: {e}"))? {
            Reply::Ok(v) => {
                lock(&self.idle).push(c);
                serde_json::from_value(v).map_err(|e| format!("Respuesta desconocida del servicio: {e}"))
            }
            Reply::Error(e) => {
                lock(&self.idle).push(c);
                Err(e)
            }
        }
    }

    pub fn status(&self) -> Status {
        self.ask(Request::Status).unwrap_or_else(offline)
    }
    pub fn config(&self) -> Res<Config> {
        self.ask(Request::Config)
    }
    pub fn save_all(&self, config: Config, devices: BTreeMap<String, DeviceEdit>) -> Res<()> {
        self.ask(Request::Save { config: Box::new(config), devices })
    }
    pub fn start(&self) -> Res<()> {
        self.ask(Request::Start)
    }
    pub fn stop(&self) {
        let _ = self.ask::<()>(Request::Stop);
    }
    pub fn is_active(&self) -> bool {
        matches!(self.status().state, State::Running | State::Paused)
    }
    pub fn update_device(&self, mac: &str, device: DeviceEdit) -> Res<()> {
        self.ask(Request::UpdateDevice { mac: mac.into(), device })
    }
    pub fn forget_device(&self, mac: &str) -> Res<()> {
        self.ask(Request::ForgetDevice { mac: mac.into() })
    }
    pub fn qr(&self) -> Res<String> {
        self.ask(Request::Qr)
    }
    pub fn update_ads(&self) -> Res<usize> {
        self.ask(Request::UpdateAds)
    }
    pub fn report(&self, version: &str) -> Res<String> {
        self.ask(Request::Report { version: version.into() })
    }
    pub fn log(&self, text: impl std::fmt::Display) {
        let _ = self.ask::<()>(Request::Log { text: text.to_string() });
    }
}

/// Lo que enseña la ventana si no hay servicio: detenido y con el motivo.
fn offline(error: String) -> Status {
    Status {
        state: State::Stopped,
        error: Some(error),
        warnings: vec![],
        elevated: true,
        needs_restart: false,
        sharing: true,
        ssid: String::new(),
        password: String::new(),
        gateway: None,
        uptime: 0,
        egress: None,
        carrier: None,
        protected: false,
        cut: false,
        adapters: vec![],
        band: None,
        channel: None,
        clients: vec![],
        previous: vec![],
        down_rate: 0,
        up_rate: 0,
        per_device: false,
        ads_blocked: 0,
        ad_list: 0,
        dns_queries: 0,
        proxy: vec![],
        proxy_error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn los_mensajes_van_y_vuelven() {
        let t = serde_json::to_string(&Request::Save { config: Default::default(), devices: Default::default() }).unwrap();
        assert!(t.starts_with(r#"{"cmd":"save""#) && !t.contains('\n'));
        assert!(matches!(serde_json::from_str(&t), Ok(Request::Save { .. })));
        let t = serde_json::to_string(&offline("x".into())).unwrap();
        assert_eq!(serde_json::from_str::<Status>(&t).unwrap().error.as_deref(), Some("x"));
        assert!(serde_json::from_str::<()>("null").is_ok());
    }
}
