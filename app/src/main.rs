#![windows_subsystem = "windows"]

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod os;
#[cfg(windows)]
#[path = "windows.rs"]
mod os;

use hotspot_core::{
    config::{Config, DeviceEdit},
    engine::{State, Status},
    notice,
};
use os::Engine;
use std::{collections::BTreeMap, sync::Arc};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WindowEvent,
};

type Eng<'a> = tauri::State<'a, Arc<Engine>>;

/// Las operaciones de red pueden tardar segundos; se sacan del hilo de la ventana.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn status(e: Eng<'_>) -> Result<Status, String> {
    let e = e.inner().clone();
    blocking(move || Ok(e.status())).await
}
#[tauri::command]
async fn config(e: Eng<'_>) -> Result<Config, String> {
    let e = e.inner().clone();
    blocking(move || os::config(&e)).await
}
#[tauri::command]
async fn save(e: Eng<'_>, config: Config, devices: BTreeMap<String, DeviceEdit>) -> Result<(), String> {
    let e = e.inner().clone();
    blocking(move || os::save(&e, config, devices)).await
}
#[tauri::command]
async fn start(e: Eng<'_>) -> Result<(), String> {
    let e = e.inner().clone();
    blocking(move || e.start()).await
}
#[tauri::command]
async fn stop(e: Eng<'_>) -> Result<(), String> {
    let e = e.inner().clone();
    blocking(move || {
        e.stop();
        Ok(())
    })
    .await
}
#[tauri::command]
async fn restart(e: Eng<'_>) -> Result<(), String> {
    let e = e.inner().clone();
    blocking(move || {
        e.stop();
        e.start()
    })
    .await
}
#[tauri::command]
async fn update_device(e: Eng<'_>, mac: String, device: DeviceEdit) -> Result<(), String> {
    let e = e.inner().clone();
    blocking(move || e.update_device(&mac, device)).await
}
#[tauri::command]
async fn forget_device(e: Eng<'_>, mac: String) -> Result<(), String> {
    let e = e.inner().clone();
    blocking(move || e.forget_device(&mac)).await
}
#[tauri::command]
async fn qr(e: Eng<'_>) -> Result<String, String> {
    let e = e.inner().clone();
    blocking(move || e.qr()).await
}
#[tauri::command]
async fn update_ads(e: Eng<'_>) -> Result<usize, String> {
    let e = e.inner().clone();
    blocking(move || e.update_ads()).await
}

#[tauri::command]
fn new_password() -> String {
    hotspot_core::config::random_password()
}
#[tauri::command]
fn version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}
/// "windows" o "linux", para enseñar solo lo que admite cada uno.
#[tauri::command]
fn system() -> &'static str {
    std::env::consts::OS
}
#[tauri::command]
fn open_network() -> Result<(), String> {
    os::open_network()
}
#[tauri::command]
async fn diagnostic(app: AppHandle, e: Eng<'_>) -> Result<String, String> {
    let (e, v) = (e.inner().clone(), version(app));
    blocking(move || os::diagnostic(&e, &v)).await
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Deja la ventana entera dentro del área libre de la pantalla, sin quedar bajo la barra de tareas.
fn fit(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let (Ok(Some(m)), Ok(outer), Ok(inner)) = (w.current_monitor(), w.outer_size(), w.inner_size()) else { return };
    let area = m.work_area();
    let (fw, fh) = (outer.width.saturating_sub(inner.width), outer.height.saturating_sub(inner.height));
    let (iw, ih) = (inner.width.min(area.size.width.saturating_sub(fw)), inner.height.min(area.size.height.saturating_sub(fh)));
    if (iw, ih) != (inner.width, inner.height) {
        let _ = w.set_size(PhysicalSize::new(iw, ih));
    }
    let x = area.position.x + (area.size.width.saturating_sub(iw + fw) / 2) as i32;
    let y = area.position.y + (area.size.height.saturating_sub(ih + fh) / 2) as i32;
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

fn toggle(app: &AppHandle) {
    let e = app.state::<Arc<Engine>>().inner().clone();
    let app = app.clone();
    std::thread::spawn(move || {
        if e.is_active() {
            e.stop();
        } else if e.start().is_err() {
            // El motivo ya está en el estado; la ventana lo muestra.
            show(&app);
        }
    });
}

/// Detiene el hotspot, deja el sistema como estaba y cierra.
fn close(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        app.state::<Arc<Engine>>().stop();
        app.exit(0);
    });
}

/// `--start`, `--stop`, `--toggle` y `--quit` funcionan también con la app ya abierta. El instalador usa `--quit`.
fn run_args(app: &AppHandle, args: &[String]) -> bool {
    let e = app.state::<Arc<Engine>>().inner().clone();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--quit") {
        close(app);
    } else if has("--toggle") {
        toggle(app);
    } else if has("--start") {
        std::thread::spawn(move || e.start());
    } else if has("--stop") {
        std::thread::spawn(move || e.stop());
    } else {
        return false;
    }
    true
}

fn main() {
    os::prepare();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !run_args(app, &args) {
                show(app);
            }
        }))
        .setup(|app| {
            let engine = Engine::new();
            app.manage(engine.clone());
            let h = app.handle().clone();

            let open = MenuItem::with_id(app, "open", "Abrir DaleWifi Hotspot", true, None::<&str>)?;
            let tog = MenuItem::with_id(app, "toggle", "Iniciar o detener", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;
            let tray = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().expect("icono incrustado").clone())
                .tooltip("DaleWifi Hotspot")
                .menu(&Menu::with_items(app, &[&open, &tog, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id().as_ref() {
                    "open" => show(app),
                    "toggle" => toggle(app),
                    "quit" => close(app),
                    _ => {}
                })
                .on_tray_icon_event(|t, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                        show(t.app_handle());
                    }
                })
                .build(app)?;

            let e = engine.clone();
            let app_handle = h.clone();
            std::thread::spawn(move || {
                if let Err(x) = os::register(include_bytes!("../icons/icon.png")) {
                    e.log(format!("Avisos: {x}"));
                }
                let mut watch = notice::Watch::default();
                let mut last = String::new();
                loop {
                    let s = e.status();
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let news = watch.update(&s, now);
                    // Con la ventana delante, lo mismo ya se está viendo en ella.
                    let looking = app_handle.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
                    if !looking && !news.is_empty() && os::config(&e).is_ok_and(|c| c.notify) {
                        for n in &news {
                            if let Err(x) = os::show(n) {
                                e.log(x);
                            }
                        }
                    }
                    let t = match s.state {
                        State::Running if s.cut => format!("{}: sin VPN, internet cortado", s.ssid),
                        State::Running => {
                            let n = s.clients.len();
                            format!("{}: {n} dispositivo{}", s.ssid, if n == 1 { "" } else { "s" })
                        }
                        State::Paused => "DaleWifi Hotspot: en pausa, sin internet".to_string(),
                        _ => "DaleWifi Hotspot: detenido".to_string(),
                    };
                    if t != last {
                        let _ = tray.set_tooltip(Some(&t));
                        last = t;
                    }
                    std::thread::sleep(std::time::Duration::from_secs(3));
                }
            });

            let args: Vec<String> = std::env::args().collect();
            if !run_args(&h, &args) {
                std::thread::spawn(move || {
                    if os::config(&engine).is_ok_and(|c| c.start_on_launch) {
                        let _ = engine.start();
                    }
                });
            }
            fit(&h);
            if !args.iter().any(|a| a == "--minimized" || a == "--quit") {
                show(&h);
            }
            Ok(())
        })
        .on_window_event(|w, ev| {
            // Cerrar la ventana deja el hotspot activo en la bandeja.
            if let WindowEvent::CloseRequested { api, .. } = ev {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            status, config, save, start, stop, restart, update_device, forget_device, qr, update_ads,
            new_password, version, system, open_network, diagnostic
        ])
        .run(tauri::generate_context!())
        .expect("no se pudo iniciar la interfaz");
}
