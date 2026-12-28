//! Lo propio de Linux: la ventana corre con el usuario y el motor en un servicio aparte.
pub use hotspot_core::client::Engine;
use hotspot_core::{
    config::{Config, DeviceEdit},
    notice::Notice,
};
use std::{collections::BTreeMap, fs, path::PathBuf, process::Command};

pub fn prepare() {
    // Con el controlador de NVIDIA, la ventana puede quedarse en blanco si WebKit usa memoria compartida con la gráfica.
    const KEY: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    if std::env::var_os(KEY).is_none() && std::path::Path::new("/proc/driver/nvidia").exists() {
        std::env::set_var(KEY, "1");
    }
}

fn home(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(default)
    })
}

fn autostart() -> PathBuf {
    home("XDG_CONFIG_HOME", ".config").join("autostart/dalewifi-hotspot.desktop")
}

/// Abrir al iniciar sesión es de cada usuario, no del servicio.
fn set_autostart(on: bool) -> Result<(), String> {
    let p = autostart();
    if on == p.exists() {
        return Ok(());
    }
    if !on {
        return fs::remove_file(&p).map_err(|e| format!("No se pudo quitar del inicio: {e}"));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=DaleWifi Hotspot\nExec=\"{}\" --minimized\nIcon=dalewifi-hotspot\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    let _ = p.parent().map(fs::create_dir_all);
    fs::write(&p, text).map_err(|e| format!("No se pudo añadir al inicio: {e}"))
}

pub fn config(e: &Engine) -> Result<Config, String> {
    Ok(Config { autostart: autostart().exists(), ..e.config()? })
}

pub fn save(e: &Engine, config: Config, devices: BTreeMap<String, DeviceEdit>) -> Result<(), String> {
    let on = config.autostart;
    e.save_all(config, devices)?;
    set_autostart(on)
}

/// Abre los ajustes de red del escritorio que haya.
pub fn open_network() -> Result<(), String> {
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
    let mut list: Vec<&[&str]> = vec![&["gnome-control-center", "network"], &["cinnamon-settings", "network"], &["nm-connection-editor"], &["systemsettings", "kcm_networkmanagement"]];
    if kde {
        list.rotate_right(1);
    }
    list.iter()
        .any(|c| Command::new(c[0]).args(&c[1..]).spawn().is_ok())
        .then_some(())
        .ok_or_else(|| "No se encontraron los ajustes de red del escritorio.".into())
}

/// Guarda el diagnóstico y abre su carpeta.
pub fn diagnostic(e: &Engine, version: &str) -> Result<String, String> {
    let text = e.report(version)?;
    let dir = home("XDG_DATA_HOME", ".local/share").join("dalewifi");
    let p = dir.join("diagnostico.txt");
    fs::create_dir_all(&dir).and_then(|_| fs::write(&p, text)).map_err(|e| format!("No se pudo guardar el diagnóstico: {e}"))?;
    let _ = Command::new("xdg-open").arg(&dir).spawn();
    Ok(p.display().to_string())
}

/// El nombre y el icono salen del paquete instalado.
pub fn register(_: &[u8]) -> Result<(), String> {
    Ok(())
}

pub fn show(n: &Notice) -> Result<(), String> {
    // El nombre lo pone el dispositivo: que no cuele formato en los escritorios que lo admiten.
    let body = n.body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    notify_rust::Notification::new()
        .appname("DaleWifi Hotspot")
        .icon("dalewifi-hotspot")
        .summary(&n.title)
        .body(&body)
        .show()
        .map(drop)
        .map_err(|e| format!("Avisos del escritorio: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn abrir_al_iniciar_sesion_se_pone_y_se_quita() {
        let dir = std::env::temp_dir().join(format!("dalewifi-{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        set_autostart(true).unwrap();
        assert!(fs::read_to_string(autostart()).unwrap().contains("--minimized\n"));
        set_autostart(false).unwrap();
        assert!(!autostart().exists());
        let _ = fs::remove_dir_all(dir);
    }
}
