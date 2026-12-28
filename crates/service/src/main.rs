//! Servicio de DaleWifi Hotspot para Linux. Corre como root y solo hace lo que le pide la ventana.
//! systemd lo arranca cuando alguien abre el socket; sin nadie conectado y con el hotspot apagado, se cierra solo.
#[cfg(target_os = "linux")]
fn main() {
    linux::main();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Este servicio es solo para Linux.");
}

#[cfg(target_os = "linux")]
mod linux {
    use hotspot_core::{
        client::{Reply, Request, SOCKET},
        engine::Engine,
        nat, Res,
    };
    use serde_json::{json, to_value, Value};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{
                fs::PermissionsExt,
                net::{UnixListener, UnixStream},
            },
        },
        sync::{
            atomic::{AtomicUsize, Ordering::SeqCst},
            Arc,
        },
        time::{Duration, Instant},
    };

    /// Permiso de polkit: quien usa la PC en persona puede; los demás necesitan ser administradores.
    const ACTION: &str = "io.github.alexeiare21.dalewifi.manage";
    /// Tope de una petición. La mayor, guardar los ajustes, ocupa unos pocos KB.
    const LIMIT: u64 = 1 << 20;
    const CLIENTS: usize = 32;

    pub fn main() {
        if !nat::elevated() {
            eprintln!("Este servicio lo inicia systemd como root. Abre la app «DaleWifi Hotspot».");
            std::process::exit(1);
        }
        // Antes de crear ningún hilo, para que todos hereden el bloqueo y la señal la recoja solo `sigwait`.
        let signals = unsafe {
            let mut s: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut s);
            libc::sigaddset(&mut s, libc::SIGTERM);
            libc::sigaddset(&mut s, libc::SIGINT);
            libc::pthread_sigmask(libc::SIG_BLOCK, &s, std::ptr::null_mut());
            s
        };
        let (listener, by_systemd) = listener().unwrap_or_else(|e| {
            eprintln!("No se pudo abrir {SOCKET}: {e}");
            std::process::exit(1);
        });
        let engine = Engine::new();
        let e = engine.clone();
        std::thread::spawn(move || {
            let mut n = 0;
            unsafe { libc::sigwait(&signals, &mut n) };
            e.stop();
            std::process::exit(0);
        });

        let clients = Arc::new(AtomicUsize::new(0));
        if by_systemd {
            let (e, c) = (engine.clone(), clients.clone());
            std::thread::spawn(move || {
                let mut since = Instant::now();
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    if c.load(SeqCst) > 0 || e.is_active() {
                        since = Instant::now();
                    } else if since.elapsed() > Duration::from_secs(20) {
                        std::process::exit(0);
                    }
                }
            });
        }
        for s in listener.incoming().flatten() {
            if clients.load(SeqCst) >= CLIENTS {
                continue;
            }
            clients.fetch_add(1, SeqCst);
            let (e, c) = (engine.clone(), clients.clone());
            std::thread::spawn(move || {
                serve(&e, s);
                c.fetch_sub(1, SeqCst);
            });
        }
    }

    /// El socket que entrega systemd o, a mano, uno propio.
    fn listener() -> std::io::Result<(UnixListener, bool)> {
        let ours = std::env::var("LISTEN_PID").is_ok_and(|p| p == std::process::id().to_string());
        if ours && std::env::var("LISTEN_FDS").is_ok_and(|n| n == "1") {
            return Ok((unsafe { UnixListener::from_raw_fd(3) }, true));
        }
        let _ = std::fs::remove_file(SOCKET);
        let l = UnixListener::bind(SOCKET)?;
        std::fs::set_permissions(SOCKET, std::fs::Permissions::from_mode(0o666))?;
        Ok((l, false))
    }

    fn serve(e: &Engine, s: UnixStream) {
        // Sin escribir nada en un rato no se ocupa una plaza, salvo quien ya demostró tener permiso.
        let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
        let allowed = allowed(&s);
        if allowed.is_ok() {
            let _ = s.set_read_timeout(None);
        }
        let Ok(mut out) = s.try_clone() else { return };
        let mut lines = BufReader::new(s);
        loop {
            let mut line = String::new();
            match lines.by_ref().take(LIMIT).read_line(&mut line) {
                Ok(n) if n > 0 && line.ends_with('\n') => {}
                _ => return,
            }
            let r = match &allowed {
                Ok(()) => serde_json::from_str(&line).map_err(|x| format!("Petición desconocida: {x}")).and_then(|r| answer(e, r)),
                Err(x) => Err(x.clone()),
            };
            let r = r.map_or_else(Reply::Error, Reply::Ok);
            let Ok(t) = serde_json::to_string(&r) else { return };
            if out.write_all((t + "\n").as_bytes()).is_err() || allowed.is_err() {
                return;
            }
        }
    }

    /// Pregunta a polkit si el proceso del otro lado puede manejar el hotspot.
    fn allowed(s: &UnixStream) -> Res<()> {
        let mut c = libc::ucred { pid: 0, uid: u32::MAX, gid: 0 };
        let mut n = std::mem::size_of_val(&c) as u32;
        let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut c as *mut _ as _, &mut n) };
        if r != 0 {
            return Err("No se pudo saber quién se conecta.".into());
        }
        if c.uid == 0 {
            return Ok(());
        }
        // Con el momento en que empezó el proceso, otro que herede su número no pasa por él.
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", c.pid)).unwrap_or_default();
        let start = stat.rsplit(')').next().and_then(|t| t.split_whitespace().nth(19)).unwrap_or("0");
        let who = format!("{},{start},{}", c.pid, c.uid);
        nat::run("pkcheck", &["--action-id", ACTION, "--process", &who]).map(drop).map_err(|e| {
            if e.starts_with("Falta") {
                e
            } else {
                "Tu usuario no tiene permiso para manejar el hotspot. Abre la app en la sesión de escritorio de esta PC.".into()
            }
        })
    }

    fn answer(e: &Engine, r: Request) -> Res<Value> {
        let done = |r: Res<()>| r.map(|_| Value::Null);
        let value = |v: serde_json::Result<Value>| v.map_err(|x| x.to_string());
        match r {
            Request::Status => value(to_value(e.status())),
            Request::Config => value(to_value(e.config())),
            Request::Save { config, devices } => done(e.save_all(*config, devices)),
            Request::Start => done(e.start()),
            Request::Stop => {
                e.stop();
                Ok(Value::Null)
            }
            Request::UpdateDevice { mac, device } => done(e.update_device(&mac, device)),
            Request::ForgetDevice { mac } => done(e.forget_device(&mac)),
            Request::Qr => e.qr().map(|t| json!(t)),
            Request::UpdateAds => e.update_ads().map(|n| json!(n)),
            Request::Report { version } => Ok(json!(e.report(&version))),
            Request::Log { text } => {
                e.log(text.chars().take(300).collect::<String>());
                Ok(Value::Null)
            }
        }
    }
}
