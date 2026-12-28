//! Motor de red de DaleWifi Hotspot. No depende de la interfaz.
pub mod config;
pub mod dhcp;
pub mod dns;
pub mod engine;
pub mod limit;
pub mod nat;
pub mod net;
pub mod notice;
pub mod outage;
pub mod power;
pub mod proxy;
pub mod softap;
pub mod traffic;
pub mod wfp;
pub mod wlan;

pub type Res<T> = Result<T, String>;

/// Bloquea un mutex aunque otro hilo haya entrado en pánico con él tomado.
pub fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
