//! Motor de red de DaleWifi Hotspot. No depende de la interfaz.
pub mod config;
pub mod dhcp;
pub mod dns;
pub mod engine;
pub mod limit;
pub mod notice;
pub mod outage;
pub mod proxy;

// Lo que depende del sistema. Los dos ofrecen los mismos módulos con las mismas funciones.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{client, nat, net, power, shape, softap, traffic, wfp, wlan};
#[cfg(windows)]
pub mod nat;
#[cfg(windows)]
pub mod net;
#[cfg(windows)]
pub mod power;
#[cfg(windows)]
pub mod softap;
#[cfg(windows)]
pub mod traffic;
#[cfg(windows)]
pub mod wfp;
#[cfg(windows)]
pub mod wlan;

/// Nombre del sistema en los mensajes.
pub const OS: &str = if cfg!(windows) { "Windows" } else { "Linux" };

pub type Res<T> = Result<T, String>;

/// Bloquea un mutex aunque otro hilo haya entrado en pánico con él tomado.
pub fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
