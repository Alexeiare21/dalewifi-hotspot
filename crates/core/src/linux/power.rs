//! Ahorro de energía del Wi-Fi y suspensión de la PC en Linux.
use crate::{lock, nat::run, wlan, Res};
use serde::{Deserialize, Serialize};
use std::{
    process::{Child, Command, Stdio},
    sync::Mutex,
};

/// Interfaz que tenía el ahorro activado.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Saved {
    pub dev: String,
}

fn saving(dev: &str) -> Res<bool> {
    run("iw", &["dev", dev, "get", "power_save"]).map(|t| t.ends_with(": on"))
}

/// Lo que habría que recordar antes de quitar el ahorro, o `None` si ya está quitado.
pub fn current() -> Res<Option<Saved>> {
    let Some(r) = wlan::connected() else { return Ok(None) };
    Ok(saving(&r.dev)?.then_some(Saved { dev: r.dev }))
}

pub fn full(s: &Saved) -> Res<()> {
    run("iw", &["dev", &s.dev, "set", "power_save", "off"]).map(drop)
}

/// Repone el ahorro, salvo que alguien lo haya cambiado mientras tanto.
pub fn restore(s: &Saved) {
    if saving(&s.dev) == Ok(false) {
        let _ = run("iw", &["dev", &s.dev, "set", "power_save", "on"]);
    }
}

static AWAKE: Mutex<Option<Child>> = Mutex::new(None);

/// Pide al sistema que no se suspenda mientras viva un proceso auxiliar.
pub fn keep_awake(on: bool) {
    let mut a = lock(&AWAKE);
    if let Some(mut c) = a.take() {
        // `cat` acaba al cerrarle la entrada, y con él systemd-inhibit. Si el servicio muere, ocurre solo.
        drop(c.stdin.take());
        let _ = c.wait();
    }
    if on {
        *a = Command::new("systemd-inhibit")
            .args(["--what=sleep:idle", "--who=DaleWifi Hotspot", "--why=El hotspot está activo", "--mode=block", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
    }
}
