#![windows_subsystem = "windows"]

use hotspot_core::config::DeviceEdit;
use hotspot_core::{
    config::Config,
    engine::{Engine, State, Status},
    notice,
};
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
fn config(e: Eng<'_>) -> Config {
    e.config()
}
#[tauri::command]
async fn save(e: Eng<'_>, config: Config, devices: BTreeMap<String, DeviceEdit>) -> Result<(), String> {
    let e = e.inner().clone();
    blocking(move || e.save_all(config, devices)).await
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
fn forget_device(e: Eng<'_>, mac: String) -> Result<(), String> {
    e.forget_device(&mac)
}
#[tauri::command]
fn qr(e: Eng<'_>) -> Result<String, String> {
    e.qr()
}
#[tauri::command]
async fn update_ads(e: Eng<'_>) -> Result<usize, String> {
    let e = e.inner().clone();
    blocking(move || e.dns.download_list()).await
}

#[tauri::command]
fn new_password() -> String {
    hotspot_core::config::random_password()
}
#[tauri::command]
fn version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}
/// Abre la lista de adaptadores de Windows.
#[tauri::command]
fn open_network() -> Result<(), String> {
    system("control.exe").arg("ncpa.cpl").spawn().map(drop).map_err(|e| format!("No se pudo abrir: {e}"))
}
/// Guarda el diagnóstico y lo enseña en el Explorador.
#[tauri::command]
async fn diagnostic(app: AppHandle, e: Eng<'_>) -> Result<String, String> {
    let (e, v) = (e.inner().clone(), version(app));
    blocking(move || {
        let p = e.diagnostic(&v)?.display().to_string();
        let mut c = std::process::Command::new(windows_dir().join("explorer.exe"));
        // El Explorador no entiende las comillas si envuelven también a /select.
        let _ = std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/select,\"{p}\"")).spawn();
        Ok(p)
    })
    .await
}

fn windows_dir() -> std::path::PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), Into::into)
}
/// Con ruta completa: la app corre como administrador y no debe ejecutar un homónimo de otra carpeta.
fn system(exe: &str) -> std::process::Command {
    std::process::Command::new(windows_dir().join("System32").join(exe))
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

/// Detiene el hotspot, deja Windows como estaba y cierra.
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
                if let Err(x) = notice::register(include_bytes!("../icons/icon.png")) {
                    e.log(format!("Avisos de Windows: {x}"));
                }
                let mut watch = notice::Watch::default();
                let mut last = String::new();
                loop {
                    let s = e.status();
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let news = watch.update(&s, now);
                    // Con la ventana delante, lo mismo ya se está viendo en ella.
                    let looking = app_handle.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
                    if !looking && e.config().notify {
                        for n in &news {
                            if let Err(x) = notice::show(n) {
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
            let auto = engine.config().start_on_launch;
            if !run_args(&h, &args) && auto {
                std::thread::spawn(move || engine.start());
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
            new_password, version, open_network, diagnostic
        ])
        .run(tauri::generate_context!())
        .expect("no se pudo iniciar la interfaz");
}
