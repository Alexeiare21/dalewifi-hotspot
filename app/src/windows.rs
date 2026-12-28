//! Lo propio de Windows: el motor vive en la ventana, que corre como administrador.
pub use hotspot_core::engine::Engine;
use hotspot_core::{
    config::{Config, DeviceEdit},
    notice::{self, Notice},
};
use std::{collections::BTreeMap, path::PathBuf, process::Command};

pub fn prepare() {}

pub fn config(e: &Engine) -> Result<Config, String> {
    Ok(e.config())
}

pub fn save(e: &Engine, config: Config, devices: BTreeMap<String, DeviceEdit>) -> Result<(), String> {
    e.save_all(config, devices)
}

/// Abre la lista de adaptadores.
pub fn open_network() -> Result<(), String> {
    system("control.exe").arg("ncpa.cpl").spawn().map(drop).map_err(|e| format!("No se pudo abrir: {e}"))
}

/// Guarda el diagnóstico y lo enseña en el Explorador.
pub fn diagnostic(e: &Engine, version: &str) -> Result<String, String> {
    let p = e.diagnostic(version)?.display().to_string();
    let mut c = Command::new(windows_dir().join("explorer.exe"));
    // El Explorador no entiende las comillas si envuelven también a /select.
    let _ = std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/select,\"{p}\"")).spawn();
    Ok(p)
}

pub fn register(icon: &[u8]) -> Result<(), String> {
    notice::register(icon)
}

pub fn show(n: &Notice) -> Result<(), String> {
    notice::show(n)
}

fn windows_dir() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), Into::into)
}

/// Con ruta completa: la app corre como administrador y no debe ejecutar un homónimo de otra carpeta.
fn system(exe: &str) -> Command {
    Command::new(windows_dir().join("System32").join(exe))
}
