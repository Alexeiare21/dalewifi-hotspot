//! Une todas las piezas: arranque, vigilancia de la ruta, dispositivos y parada limpia.
use crate::{
    config::{wifi_uri, Config, Device, DeviceEdit, Mode},
    dhcp::{self, Dhcp},
    dns::{self, Dns},
    limit::{self, Demand, Gate},
    lock,
    nat::{self, Journal},
    net::{self, Adapter, Kind},
    outage::{self, Outage},
    power,
    proxy::{self, Access, Link, Proxy},
    softap::SoftAp,
    traffic::{Count, Meter},
    wfp::{self, Policy, Wfp},
    wlan, Res, OS,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    net::Ipv4Addr,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Stopped,
    Starting,
    Running,
    Stopping,
    /// Sin red hasta que la PC recupere internet.
    Paused,
}

#[derive(Serialize, Deserialize)]
pub struct Client {
    pub mac: String,
    pub ip: Ipv4Addr,
    pub name: String,
    pub private_mac: bool,
    pub blocked: bool,
    pub fixed: bool,
    pub limited: bool,
    pub priority: bool,
    pub isolated: bool,
    /// Momento en que se conectó.
    pub since: u64,
    pub down_rate: u64,
    pub up_rate: u64,
    pub down: u64,
    pub up: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Known {
    pub mac: String,
    pub name: String,
    pub last_seen: u64,
    pub blocked: bool,
    pub down: u64,
    pub up: u64,
}

#[derive(Serialize, Deserialize)]
pub struct LinkStatus {
    pub id: String,
    pub name: String,
    pub healthy: bool,
    pub conns: u64,
    pub bytes: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Status {
    pub state: State,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub elevated: bool,
    pub needs_restart: bool,
    /// Comparte internet, según lo que está en marcha.
    pub sharing: bool,
    pub ssid: String,
    pub password: String,
    pub gateway: Option<Ipv4Addr>,
    pub uptime: u64,
    pub egress: Option<Adapter>,
    /// Red física por la que viaja la VPN.
    pub carrier: Option<Adapter>,
    pub protected: bool,
    pub cut: bool,
    pub adapters: Vec<Adapter>,
    pub band: Option<String>,
    /// Canal del Wi-Fi de la PC. Con una sola tarjeta, el hotspot emite en el mismo.
    pub channel: Option<u32>,
    pub clients: Vec<Client>,
    pub previous: Vec<Known>,
    pub down_rate: u64,
    pub up_rate: u64,
    pub per_device: bool,
    pub ads_blocked: u64,
    pub ad_list: usize,
    pub dns_queries: u64,
    pub proxy: Vec<LinkStatus>,
    pub proxy_error: Option<String>,
}

/// Si el Wi-Fi no lo identifica, tiempo sin enviar nada tras el que se da por ido a un dispositivo con dirección fijada.
const QUIET: Duration = Duration::from_secs(600);

/// Si un dispositivo sigue aquí. `station` es lo que dice el Wi-Fi, cuando lo identifica. Una dirección fijada no
/// caduca, así que por sí sola no prueba nada: `heard` es cuánto hace que envió datos, si se puede medir.
fn present(station: Option<bool>, n: &net::Neighbor, metered: bool, heard: Option<Duration>) -> bool {
    station.unwrap_or(n.reachable || (n.permanent && (!metered || heard.is_some_and(|t| t < QUIET))))
}

struct Seen {
    mac: String,
    last: Instant,
    since: u64,
}

struct Running {
    ap: Option<SoftAp>,
    dns: Option<Dns>,
    dhcp: Option<Dhcp>,
    proxy: Option<Proxy>,
    gate: Option<Gate>,
    meter: Option<Meter>,
    nat: Option<nat::Kind>,
    /// Evita reintentar sin fin si no se pudo volver a activar.
    nat_failed: bool,
    /// Evita reintentar sin fin si no se pudo cambiar.
    power_failed: bool,
    wfp: Option<Wfp>,
    journal: Journal,
    private: Adapter,
    gateway: Ipv4Addr,
    ssid: String,
    password: String,
    /// Configuración con la que arrancó, para saber si un cambio exige reiniciar.
    cfg: Config,
    since: Instant,
    warnings: Vec<String>,
    egress: Option<u32>,
    seen: Arc<Mutex<HashMap<Ipv4Addr, Seen>>>,
    probing: Arc<AtomicBool>,
    last: HashMap<Ipv4Addr, Count>,
    /// Bytes enviados por cada dirección y cuándo crecieron por última vez.
    heard: HashMap<Ipv4Addr, (u64, Instant)>,
    rates: HashMap<Ipv4Addr, Count>,
    total: Count,
    rate: Count,
    /// Mejor velocidad reciente de la red, para repartir cuando alguien tiene prioridad.
    peak: Count,
    /// Segundos que los demás siguen cediendo paso.
    yielding: Count,
    tick: Instant,
}

impl Running {
    fn new(cfg: &Config) -> Running {
        Running {
            ap: None,
            dns: None,
            dhcp: None,
            proxy: None,
            gate: None,
            meter: None,
            nat: None,
            nat_failed: false,
            power_failed: false,
            wfp: None,
            journal: Journal::load().unwrap_or_default(),
            private: Adapter {
                id: String::new(),
                index: 0,
                name: String::new(),
                desc: String::new(),
                kind: Kind::Hotspot,
                up: false,
                ipv4: None,
                gateway: None,
                dns: vec![],
                internet: false,
            },
            gateway: cfg.gateway(),
            ssid: cfg.ssid.clone(),
            password: cfg.password.clone(),
            cfg: cfg.clone(),
            since: Instant::now(),
            warnings: vec![],
            egress: None,
            seen: Default::default(),
            probing: Default::default(),
            last: HashMap::new(),
            heard: HashMap::new(),
            rates: HashMap::new(),
            total: Count::default(),
            rate: Count::default(),
            peak: Count::default(),
            yielding: Count::default(),
            tick: Instant::now(),
        }
    }
}

impl Drop for Running {
    /// También limpia un arranque a medias. Los filtros se retiran al final para no abrir un hueco sin protección.
    fn drop(&mut self) {
        self.ap = None;
        self.proxy = None;
        self.dns = None;
        self.dhcp = None;
        self.gate = None;
        self.meter = None;
        if let Some(k) = self.nat.take() {
            nat::disable(k, &mut self.journal);
        }
        if self.wfp.is_some() {
            let _ = nat::firewall(false);
        }
        self.journal.undo();
        self.wfp = None;
    }
}

pub struct Engine {
    rt: tokio::runtime::Runtime,
    cfg: Mutex<Config>,
    run: Mutex<Option<Running>>,
    state: Mutex<(State, Option<String>)>,
    op: Mutex<()>,
    /// Una aplicación de ajustes cada vez, para que la última sea siempre la más nueva.
    live: Mutex<()>,
    adapters: Mutex<(Vec<Adapter>, Option<u32>)>,
    channel: Mutex<Option<u32>>,
    pub dns: Arc<dns::Shared>,
    dhcp: Arc<dhcp::Shared>,
    px: Arc<proxy::Shared>,
    local_proxy: Mutex<(Option<(u16, Proxy)>, Option<String>)>,
    elevated: bool,
    /// Últimos sucesos, para el diagnóstico. Nunca llevan contraseñas ni nombres de dispositivos.
    events: Mutex<VecDeque<String>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Hora local, como «28/12 09:05:00».
fn clock() -> String {
    #[cfg(windows)]
    let (d, m, h, min, s) = {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        (t.wDay, t.wMonth, t.wHour, t.wMinute, t.wSecond)
    };
    #[cfg(target_os = "linux")]
    let (d, m, h, min, s) = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&libc::time(std::ptr::null_mut()), &mut t);
        (t.tm_mday, t.tm_mon + 1, t.tm_hour, t.tm_min, t.tm_sec)
    };
    format!("{d:02}/{m:02} {h:02}:{min:02}:{s:02}")
}

/// Campos que no pueden cambiar sin volver a crear la red.
fn structural(c: &Config) -> impl PartialEq {
    (
        (c.mode, c.source.clone(), c.ssid.clone(), c.password.clone(), c.wired_adapter.clone(), c.band.clone()),
        (c.repeater_same_name, c.gateway(), c.metered, c.needs_own_dhcp(), c.combine, c.combine_port),
    )
}

pub fn repeater_name(ssid: &str, same: bool) -> String {
    if same {
        return ssid.to_string();
    }
    let mut end = ssid.len().min(32 - 4);
    while !ssid.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}-EXT", &ssid[..end])
}

impl Engine {
    pub fn new() -> Arc<Engine> {
        let elevated = nat::elevated();
        // En las pruebas no: desharía los cambios de un hotspot que esté en marcha.
        if elevated && !cfg!(test) {
            Journal::recover();
        }
        let e = Arc::new(Engine {
            rt: tokio::runtime::Runtime::new().expect("no se pudo crear el runtime de red"),
            cfg: Mutex::new(Config::load()),
            run: Mutex::new(None),
            state: Mutex::new((State::Stopped, None)),
            op: Mutex::new(()),
            live: Mutex::new(()),
            adapters: Mutex::new((vec![], None)),
            channel: Mutex::new(None),
            dns: Default::default(),
            dhcp: Default::default(),
            px: Default::default(),
            local_proxy: Mutex::new((None, None)),
            elevated,
            events: Default::default(),
        });
        e.dns.load_list();
        e.refresh();
        e.apply_live();
        // La caída de una VPN se atiende al momento, sin esperar al repaso periódico.
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        // Y también al entregar una dirección, para que el aislamiento no espere al siguiente repaso.
        *lock(&e.dhcp.leased) = Some(tx.clone());
        net::watch_routes(tx);
        let weak = Arc::downgrade(&e);
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                let Some(e) = weak.upgrade() else { return };
                if e.is_running() {
                    e.refresh();
                    e.apply_live();
                }
                drop(e);
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let weak = Arc::downgrade(&e);
        std::thread::spawn(move || {
            let mut n = 0u64;
            let mut awake = false;
            while let Some(e) = weak.upgrade() {
                e.tick(n);
                // El estado de energía pertenece al hilo que lo pide, por eso se gestiona aquí.
                let want = e.is_active() && lock(&e.cfg).prevent_sleep;
                if want != awake {
                    power::keep_awake(want);
                    awake = want;
                }
                drop(e);
                n += 1;
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        // Comprobar internet y reanudar tarda segundos, por eso va en su propio hilo.
        let weak = Arc::downgrade(&e);
        std::thread::spawn(move || {
            let mut o = Outage::default();
            while let Some(e) = weak.upgrade() {
                let wait = e.watch_internet(&mut o);
                drop(e);
                std::thread::sleep(wait);
            }
        });
        e
    }

    pub fn log(&self, text: impl std::fmt::Display) {
        let mut l = lock(&self.events);
        if l.len() == 300 {
            l.pop_front();
        }
        l.push_back(format!("{}  {text}", clock()));
    }

    /// Internet que tienen los dispositivos: por la red elegida, o por la que use la PC.
    fn internet(&self, source: &str) -> outage::Net {
        self.refresh();
        let index = if source == "auto" {
            self.egress().map(|_| None)
        } else {
            lock(&self.adapters).0.iter().find(|a| a.id == source && a.up && a.internet).map(|a| Some(a.index))
        };
        let Some(index) = index else { return outage::Net::NoRoute };
        // Con tráfico hacia los dispositivos no hace falta preguntar: una línea saturada podría no contestar a tiempo.
        let busy = lock(&self.run).as_ref().is_some_and(|r| r.rate.down > 20_000);
        if busy || outage::reachable(index) {
            outage::Net::Online
        } else {
            outage::Net::Unreachable
        }
    }

    /// Pausa y reanuda según haya internet. Devuelve cuánto esperar hasta la próxima comprobación.
    fn watch_internet(&self, o: &mut Outage) -> Duration {
        let cfg = self.config();
        let source = lock(&self.run).as_ref().map_or(cfg.source.clone(), |r| r.cfg.source.clone());
        let on = cfg.pause_offline && cfg.allow_internet && source != "none";
        let state = lock(&self.state).0;
        match state {
            State::Running if on => {
                if o.lasting(self.internet(&source), Instant::now()) {
                    self.pause();
                    o.reset();
                }
            }
            State::Paused => {
                if (!on || o.over(self.internet(&source))) && !self.resume() {
                    return Duration::from_secs(30);
                }
            }
            _ => o.reset(),
        }
        Duration::from_secs(5)
    }

    fn pause(&self) {
        let _op = lock(&self.op);
        // Mientras se comprobaba, pudo detenerse o cambiarse el ajuste.
        let state = lock(&self.state).0;
        if state == State::Running && self.config().pause_offline {
            self.log("La PC no tiene internet: hotspot en pausa");
            self.shutdown(State::Paused, None);
        }
    }

    /// Vuelve a encender la red. Si falla, sigue en pausa y se reintenta.
    fn resume(&self) -> bool {
        let _op = lock(&self.op);
        let state = lock(&self.state).0;
        state != State::Paused || self.launch(State::Paused).is_ok()
    }

    /// Funcionando, o en pausa a la espera de internet.
    pub fn is_active(&self) -> bool {
        self.is_running() || lock(&self.state).0 == State::Paused
    }

    pub fn config(&self) -> Config {
        lock(&self.cfg).clone()
    }

    pub fn is_running(&self) -> bool {
        lock(&self.run).is_some()
    }

    /// Guarda de una vez los ajustes y los cambios de dispositivos: o vale todo, o no se aplica nada.
    pub fn save_all(&self, mut new: Config, devices: BTreeMap<String, DeviceEdit>) -> Res<()> {
        {
            let mut c = lock(&self.cfg);
            new.devices = c.devices.clone();
            for (mac, edit) in devices {
                new.devices.entry(mac).or_default().edit(edit)?;
            }
            new.validate()?;
            if new.autostart != c.autostart {
                if !self.elevated {
                    return Err("Abre la app como administrador para cambiar el inicio con Windows.".into());
                }
                nat::autostart(new.autostart)?;
            }
            if let Err(e) = new.save() {
                if new.autostart != c.autostart {
                    let _ = nat::autostart(c.autostart);
                }
                return Err(e);
            }
            *c = new;
        }
        self.apply_live();
        Ok(())
    }

    pub fn update_device(&self, mac: &str, edit: DeviceEdit) -> Res<()> {
        {
            let mut c = lock(&self.cfg);
            let mut new = c.clone();
            new.devices.entry(mac.to_string()).or_default().edit(edit)?;
            new.validate()?;
            new.save()?;
            *c = new;
        }
        self.apply_live();
        Ok(())
    }

    pub fn forget_device(&self, mac: &str) -> Res<()> {
        let mut c = lock(&self.cfg);
        let mut new = c.clone();
        new.devices.remove(mac);
        new.save()?;
        *c = new;
        Ok(())
    }

    /// Descarga la lista de anuncios y devuelve cuántos dominios tiene.
    pub fn update_ads(&self) -> Res<usize> {
        self.dns.download_list()
    }

    pub fn qr(&self) -> Res<String> {
        let r = lock(&self.run);
        let r = r.as_ref().filter(|r| r.ap.is_some()).ok_or("Inicia el hotspot para ver el código.")?;
        let code = qrcode::QrCode::new(wifi_uri(&r.ssid, &r.password)).map_err(|e| e.to_string())?;
        Ok(code.render::<qrcode::render::svg::Color>().quiet_zone(true).min_dimensions(240, 240).build())
    }

    fn refresh(&self) {
        if let Ok(a) = net::adapters() {
            let new = (a, net::egress_index());
            let name = |g: &(Vec<Adapter>, Option<u32>)| {
                g.0.iter().find(|a| Some(a.index) == g.1 && a.internet).map_or("ninguna".to_string(), |a| format!("{} ({:?})", a.name, a.kind))
            };
            let mut g = lock(&self.adapters);
            let (old, now) = (name(&g), name(&new));
            *g = new;
            drop(g);
            if old != now {
                self.log(format!("Salida a internet: {now}"));
            }
        }
    }

    fn egress(&self) -> Option<Adapter> {
        let g = lock(&self.adapters);
        g.0.iter().find(|a| Some(a.index) == g.1 && a.internet).cloned()
    }

    /// Aplica lo que puede cambiar en caliente. Se repite al cambiar la ruta.
    fn apply_live(&self) {
        let _live = lock(&self.live);
        let mut cfg = self.config();
        let (combine, port) = (cfg.combine, cfg.combine_port);
        // El origen y el puerto exigen reiniciar: mientras tanto rige lo que está en marcha.
        if let Some(r) = lock(&self.run).as_ref() {
            cfg.source = r.cfg.source.clone();
            (cfg.combine, cfg.combine_port) = (r.cfg.combine, r.cfg.combine_port);
        }
        let egress = self.egress();
        let vpn = egress.as_ref().filter(|e| e.kind == Kind::Vpn);

        self.dns.adblock.store(cfg.adblock, Relaxed);
        let ups = cfg.dns_servers().unwrap_or_else(|| {
            let own = egress.as_ref().map(|e| e.dns.clone()).unwrap_or_default();
            // Una VPN sin DNS propio usa uno público a través del túnel, no el del router.
            if own.is_empty() { vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(9, 9, 9, 9)] } else { own }
        });
        *self.dns.upstream.write().unwrap() = ups;
        self.dns.closed.store(!cfg.allow_internet || cfg.source == "none" || (cfg.vpn_only && vpn.is_none()), Relaxed);
        *lock(&self.dhcp.fixed) = cfg.devices.iter().filter_map(|(m, d)| Some((m.clone(), d.fixed_ip?))).collect();

        let mut blocked = vec![];
        if let Some(r) = lock(&self.run).as_mut() {
            if !cfg.wifi_full_power {
                r.power_failed = false;
                if let Some(p) = r.journal.power.take() {
                    power::restore(&p);
                    r.journal.save();
                }
            } else if self.elevated && r.journal.power.is_none() && !r.power_failed {
                let done = power::current().and_then(|p| {
                    let Some(p) = p else { return Ok(()) };
                    // Se anota antes de cambiarlo, por si la app se cierra justo entonces.
                    r.journal.power = Some(p.clone());
                    r.journal.save();
                    power::full(&p)
                });
                if let Err(e) = done {
                    r.power_failed = true;
                    self.log(format!("Ahorro de energía del Wi-Fi: {e}"));
                }
            }
            blocked = lock(&r.seen)
                .iter()
                .filter(|(_, s)| cfg.devices.get(&s.mac).is_some_and(|d| d.blocked))
                .map(|(ip, _)| *ip)
                .collect();
            blocked.sort();
            if let Some(w) = &mut r.wfp {
                let macs: Vec<_> = cfg.devices.iter().filter(|(_, d)| d.blocked).map(|(m, _)| net::parse_mac(m)).collect();
                // También los que Windows ya conoce y aún no salen en la lista: recién llegados o en reposo.
                let mut isolated: Vec<_> = lock(&r.seen)
                    .iter()
                    .map(|(ip, s)| (s.mac.clone(), *ip))
                    .chain(net::neighbors(r.private.index).into_iter().map(|n| (n.mac, n.ip)))
                    .filter(|(mac, _)| cfg.devices.get(mac).is_some_and(|d| d.isolated))
                    .map(|(mac, ip)| (net::parse_mac(&mac), ip))
                    .collect();
                isolated.sort();
                isolated.dedup();
                let rules = wfp::rules(&Policy {
                    private_if: r.private.index,
                    allow_internet: cfg.allow_internet,
                    allow_pc: cfg.allow_lan,
                    vpn_only: cfg.vpn_only,
                    vpn_if: vpn.map(|v| v.index),
                    blocked: &macs,
                    isolated: &isolated,
                    gateway: r.gateway,
                    proxy: cfg.combine.then_some(cfg.combine_port),
                });
                if let Err(e) = w.apply(&rules) {
                    r.warnings.retain(|w| !w.starts_with("Filtro de red"));
                    r.warnings.push(e);
                }
            }
            if !cfg.allow_internet {
                r.nat_failed = false;
            }
            // Sin NAT no hay salida: es el corte de internet que Windows respeta siempre.
            if cfg.source != "none" && cfg.allow_internet != r.nat.is_some() {
                if let Some(k) = r.nat.take() {
                    nat::disable(k, &mut r.journal);
                } else if !r.nat_failed {
                    match nat::enable(r.gateway, egress.as_ref(), &r.private.id, &mut r.journal) {
                        Ok(k) => r.nat = Some(k),
                        Err(e) => {
                            r.nat_failed = true;
                            r.warnings.push(e);
                        }
                    }
                }
                r.journal.save();
            }
            if let (Some(e), Some(kind)) = (&egress, r.nat) {
                if r.egress != Some(e.index) {
                    if net::set_forwarding(e.index, true) == Ok(false) {
                        r.journal.forwarding.push(e.id.clone());
                    }
                    if r.egress.is_some() {
                        if let Err(x) = nat::moved(kind, e, &r.private.id, &mut r.journal) {
                            r.warnings.push(x);
                        }
                    }
                    r.journal.save();
                    #[cfg(target_os = "linux")]
                    if let Err(x) = nat::guard(&r.journal.forwarding, &r.private.id) {
                        r.warnings.push(x);
                    }
                    r.egress = Some(e.index);
                }
            }
        }

        // El combinador saldría por la red física: "solo VPN" y "no compartir" lo cierran para los dispositivos.
        *self.px.access.write().unwrap() =
            Access { open: cfg.source != "none" && cfg.allow_internet && !cfg.vpn_only, lan: cfg.allow_lan, blocked: blocked.into_iter().collect::<HashSet<_>>() };
        // El proxy de esta PC sí cambia en caliente.
        (cfg.combine, cfg.combine_port) = (combine, port);
        self.apply_links(&cfg);
    }

    fn apply_links(&self, cfg: &Config) {
        let list = lock(&self.adapters).0.clone();
        {
            let mut links = self.px.links.write().unwrap();
            *links = cfg
                .members
                .iter()
                .filter_map(|m| {
                    let a = list.iter().find(|a| a.id == m.id && a.up && a.internet)?;
                    let ip = a.ipv4?;
                    let same = links.iter().find(|l| l.id == m.id && l.ip == ip && l.index == a.index && l.weight == m.weight);
                    Some(same.cloned().unwrap_or_else(|| {
                        Arc::new(Link::new(a.id.clone(), a.name.clone(), a.index, ip, m.weight))
                    }))
                })
                .collect();
        }
        let mut p = lock(&self.local_proxy);
        if !cfg.combine {
            *p = (None, None);
        } else if p.0.as_ref().map(|x| x.0) != Some(cfg.combine_port) {
            p.0 = None;
            *p = match self.rt.block_on(Proxy::start(Ipv4Addr::LOCALHOST, cfg.combine_port, self.px.clone())) {
                Ok(x) => (Some((cfg.combine_port, x)), None),
                Err(e) => (None, Some(e)),
            };
        }
    }

    pub fn start(&self) -> Res<()> {
        let _op = lock(&self.op);
        self.launch(State::Stopped)
    }

    /// Con `op` tomado. Si falla, el estado queda en `fallback` con el motivo.
    fn launch(&self, fallback: State) -> Res<()> {
        if self.is_running() {
            return Ok(());
        }
        *lock(&self.state) = (State::Starting, None);
        let r = self.build();
        match r {
            Ok(r) => {
                *lock(&self.run) = Some(r);
                self.apply_live();
                *lock(&self.state) = (State::Running, None);
                self.log("Hotspot en marcha");
                Ok(())
            }
            Err(e) => {
                self.log(format!("No se pudo iniciar: {e}"));
                *lock(&self.state) = (fallback, Some(e.clone()));
                Err(e)
            }
        }
    }

    pub fn stop(&self) {
        let _op = lock(&self.op);
        self.shutdown(State::Stopped, None);
        let mut s = lock(&self.state);
        if s.0 == State::Paused {
            *s = (State::Stopped, None);
        }
    }

    fn shutdown(&self, end: State, error: Option<String>) {
        let Some(r) = lock(&self.run).take() else { return };
        *lock(&self.state) = (State::Stopping, None);
        drop(r);
        let _ = lock(&self.cfg).save();
        self.log(error.as_deref().unwrap_or("Hotspot apagado"));
        *lock(&self.state) = (end, error);
    }

    fn build(&self) -> Res<Running> {
        let cfg = self.config();
        cfg.validate()?;
        self.refresh();
        let share = cfg.source != "none";
        // Una red sin internet y con el DHCP de Windows no toca nada del sistema.
        let privileged = share || cfg.mode != Mode::Hotspot || cfg.needs_own_dhcp();
        if privileged && !self.elevated {
            return Err(format!("Compartir internet cambia la red de {OS}. Abre la app como administrador."));
        }
        if cfg.custom_range {
            let own = if cfg.mode == Mode::Wired { cfg.wired_adapter.as_str() } else { "" };
            if let Some(a) = same_range(&lock(&self.adapters).0, cfg.gateway(), own) {
                let [x, y, z, _] = cfg.gateway().octets();
                return Err(format!("{} ya usa el rango {x}.{y}.{z}. Elige otro en Preferencias.", a.name));
            }
        }
        let mut r = Running::new(&cfg);
        if share {
            self.choose_source(&cfg, &mut r)?;
        }
        if self.elevated {
            r.wfp = Some(Wfp::open()?);
            nat::firewall(true).map_err(|e| format!("Firewall de {OS}: {e}"))?;
        }

        if cfg.mode == Mode::Wired {
            self.wired(&cfg, &mut r)?;
        } else {
            if cfg.mode == Mode::Repeater {
                let (s, p) = wlan::current_credentials()?;
                r.ssid = repeater_name(&s, cfg.repeater_same_name);
                r.password = p;
            }
            if let Some(w) = r.wfp.as_ref().filter(|_| cfg.needs_own_dhcp()) {
                // Antes de encender el Wi-Fi: un teléfono que entre solo recibiría la dirección de Windows, que no
                // lleva DNS, y se quedaría conectado sin internet. Windows abre su DHCP también en la dirección añadida.
                w.mute_system_dhcp(&[Ipv4Addr::new(192, 168, 137, 1), r.gateway])?;
            }
            let taken = net::wifi_direct_in_use(&net::adapters()?);
            r.ap = Some(SoftAp::start(&r.ssid, &r.password, &cfg.band).map_err(|e| if taken { OTHER_AP.into() } else { e })?);
            r.private = wait_private()?;
        }

        let own = cfg.needs_own_dhcp();
        if own && r.private.ipv4 != Some(r.gateway) {
            net::add_ip(r.private.index, r.gateway)?;
            r.journal.ip = Some((r.private.id.clone(), r.gateway));
            r.journal.save();
        }
        // Reglas antes que NAT: ningún paquete sale sin pasar por ellas.
        if let Some(w) = &mut r.wfp {
            let vpn = self.egress().filter(|e| e.kind == Kind::Vpn).map(|e| e.index);
            w.apply(&wfp::rules(&Policy {
                private_if: r.private.index,
                allow_internet: cfg.allow_internet,
                allow_pc: cfg.allow_lan,
                vpn_only: cfg.vpn_only,
                vpn_if: vpn,
                blocked: &cfg.devices.iter().filter(|(_, d)| d.blocked).map(|(m, _)| net::parse_mac(m)).collect::<Vec<_>>(),
                isolated: &[],
                gateway: r.gateway,
                proxy: cfg.combine.then_some(cfg.combine_port),
            }))?;
        }
        if share {
            let e = self.egress();
            if cfg.allow_internet {
                r.nat = Some(nat::enable(r.gateway, e.as_ref(), &r.private.id, &mut r.journal)?);
            }
            if !net::set_forwarding(r.private.index, true)? {
                r.journal.forwarding.push(r.private.id.clone());
            }
            r.journal.save();
        }

        // Windows tarda un instante en dejar usar una IP recién añadida.
        match self.retry(|| self.rt.block_on(Dns::start(r.gateway, 53, self.dns.clone()))) {
            Ok(d) => r.dns = Some(d),
            Err(e) if own || cfg.adblock || cfg.vpn_only || cfg.dns != "auto" => return Err(e),
            Err(e) => r.warnings.push(format!("{e}. Se usa el DNS de {OS}.")),
        }
        let mtu = self.egress().filter(|e| e.kind == Kind::Vpn).map(|_| 1420);
        let start = |passive| {
            // Por cable, ARP responde bien y así se sabe quién se desconecta.
            let pin = (cfg.mode != Mode::Wired).then_some(r.private.index);
            Dhcp::start(dhcp::Settings { gateway: r.gateway, mtu, metered: cfg.metered, passive, index: r.private.index, pin }, self.dhcp.clone())
        };
        if own {
            r.dhcp = Some(start(false)?);
        } else {
            // Solo sirve para mostrar nombres. Si falla, no afecta a la conexión.
            r.dhcp = start(true).ok();
        }
        match Meter::start(r.gateway, &r.private.id, &net::mac(r.private.index)) {
            Ok(m) => {
                match Gate::start(&r.private.id, m.counts.clone()) {
                    Ok(g) => r.gate = Some(g),
                    Err(e) => r.warnings.push(e),
                }
                r.meter = Some(m);
            }
            Err(e) if self.elevated => r.warnings.push(e),
            Err(_) => {}
        }
        if cfg.combine {
            match self.rt.block_on(Proxy::start(r.gateway, cfg.combine_port, self.px.clone())) {
                Ok(p) => r.proxy = Some(p),
                Err(e) => r.warnings.push(e),
            }
        }
        let (i, o) = net::counters(r.private.index);
        r.total = Count { down: o, up: i };
        r.since = Instant::now();
        r.tick = Instant::now();
        Ok(r)
    }

    fn retry<T>(&self, mut f: impl FnMut() -> Res<T>) -> Res<T> {
        for _ in 0..8 {
            if let Ok(v) = f() {
                return Ok(v);
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        f()
    }

    fn choose_source(&self, cfg: &Config, r: &mut Running) -> Res<()> {
        let current = self.egress();
        if cfg.source == "auto" {
            if current.is_none() {
                r.warnings.push("La PC no tiene internet ahora. El hotspot lo compartirá cuando vuelva.".into());
            }
            return Ok(());
        }
        let a = lock(&self.adapters).0.iter().find(|a| a.id == cfg.source).cloned();
        let a = a.filter(|a| a.up).ok_or("La red elegida no está conectada. Conéctala o usa Automático.")?;
        if !a.internet {
            return Err(if a.kind == Kind::Vpn {
                format!("{} solo da acceso a su red privada. Para compartir internet, su configuración necesita AllowedIPs = 0.0.0.0/0.", a.name)
            } else {
                format!("{} no tiene salida a internet.", a.name)
            });
        }
        if current.as_ref().map(|c| c.index) == Some(a.index) {
            return Ok(());
        }
        let old = net::set_metric(a.index, Some(1))?;
        // Si quedaba pendiente de una vez anterior, el valor original es aquel.
        if r.journal.metric.as_ref().is_none_or(|m| m.0 != a.id) {
            r.journal.metric = Some((a.id.clone(), old));
        }
        r.journal.save();
        self.refresh();
        match self.egress() {
            Some(e) if e.index != a.index => {
                Err(format!("{} tiene prioridad sobre {} en {OS}. Desconéctala o elige Automático.", e.name, a.name))
            }
            _ => Ok(()),
        }
    }

    fn wired(&self, cfg: &Config, r: &mut Running) -> Res<()> {
        let a = lock(&self.adapters).0.iter().find(|a| a.id == cfg.wired_adapter).cloned();
        let a = a.filter(|a| a.up).ok_or("Conecta el cable de red y elige el adaptador que dará internet.")?;
        if self.egress().is_some_and(|e| e.index == a.index) {
            return Err(format!("{} es tu conexión a internet. Elige otro adaptador para repartirla.", a.name));
        }
        // Dos servidores DHCP en la misma red dejarían sin conexión a los demás equipos.
        if let (Some(g), Some(ip)) = (a.gateway, a.ipv4) {
            if net::arp_alive(g, ip) {
                return Err(format!("{} ya está conectado a un router ({g}). Conéctalo a un switch o equipo sin router.", a.name));
            }
        }
        r.private = a;
        r.ssid = String::new();
        r.password = String::new();
        Ok(())
    }

    fn tick(&self, n: u64) {
        let dead = || lock(&self.run).as_ref().is_some_and(|r| r.ap.as_ref().is_some_and(|a| !a.running()));
        if dead() {
            let _op = lock(&self.op);
            // Mientras se esperaba, pudo reiniciarse a mano.
            if dead() {
                self.shutdown(State::Stopped, Some(format!("{OS} apagó el punto de acceso. Si usas otra app de hotspot, detén el suyo y vuelve a iniciar este.")));
            }
            return;
        }
        if n % 3 == 0 {
            self.refresh();
            if *lock(&self.state) == (State::Running, None) || !self.is_running() {
                self.apply_live();
            }
        }
        if n % 15 == 0 {
            *lock(&self.channel) = wlan::channel();
            #[cfg(target_os = "linux")]
            self.keep();
        }
        self.measure();
        if n % 60 == 59 && self.is_running() {
            let _ = lock(&self.cfg).save();
        }
    }

    /// Repone lo que otros programas hayan quitado: el paso en el cortafuegos y la prioridad de la red elegida,
    /// que Linux olvida al reconectarla.
    #[cfg(target_os = "linux")]
    fn keep(&self) {
        let list = lock(&self.adapters).0.clone();
        let mut g = lock(&self.run);
        let Some(r) = g.as_mut() else { return };
        if let Some(w) = &mut r.wfp {
            w.keep();
        }
        if let Some((id, _)) = &r.journal.metric {
            if let Some(a) = list.iter().find(|a| a.id == *id && a.up && a.internet && Some(a.index) != r.egress) {
                let _ = net::set_metric(a.index, Some(1));
            }
        }
    }

    fn measure(&self) {
        let mut cfg = lock(&self.cfg);
        let mut g = lock(&self.run);
        let Some(r) = g.as_mut() else { return };
        let dt = r.tick.elapsed().as_secs_f64().max(0.2);
        r.tick = Instant::now();
        let per = |a: u64, b: u64| (a.saturating_sub(b) as f64 / dt) as u64;

        let (i, o) = net::counters(r.private.index);
        r.rate = Count { down: per(o, r.total.down), up: per(i, r.total.up) };
        r.total = Count { down: o, up: i };

        let counts = r.meter.as_ref().map(|m| lock(&m.counts).clone()).unwrap_or_default();
        let names = lock(&self.dhcp.names).clone();
        for (ip, c) in &counts {
            let h = r.heard.entry(*ip).or_insert((c.up, r.tick));
            if c.up > h.0 {
                *h = (c.up, r.tick);
            }
        }
        r.rates.clear();
        for (ip, s) in lock(&r.seen).iter_mut() {
            let d = cfg.devices.entry(s.mac.clone()).or_default();
            d.last_seen = now();
            if let Some(h) = names.get(&s.mac) {
                d.hostname = h.clone();
            }
            let c = counts.get(ip).copied().unwrap_or_default();
            let l = r.last.insert(*ip, c).unwrap_or_default();
            // Quien envía datos sigue aquí, aunque no conteste a la comprobación.
            if c.up > l.up {
                s.last = Instant::now();
            }
            d.down += c.down.saturating_sub(l.down);
            d.up += c.up.saturating_sub(l.up);
            r.rates.insert(*ip, Count { down: per(c.down, l.down), up: per(c.up, l.up) });
        }
        // Si el adaptador no lleva contadores, se usa la suma por dispositivo.
        if r.rate == Count::default() {
            for c in r.rates.values() {
                r.rate.down += c.down;
                r.rate.up += c.up;
            }
        }

        if let Some(g) = &r.gate {
            let list: Vec<Demand> = lock(&r.seen)
                .iter()
                .filter_map(|(ip, s)| {
                    let d = cfg.devices.get(&s.mac)?;
                    let (down, up) = d.limits();
                    let rate = r.rates.get(ip).copied().unwrap_or_default();
                    Some(Demand { ip: *ip, mac: net::parse_mac(&s.mac), limit: Count { down, up }, priority: d.priority, rate })
                })
                .collect();
            // El máximo se olvida despacio para seguir a una red que empeora.
            r.peak.down = r.rate.down.max(r.peak.down - r.peak.down / 200);
            r.peak.up = r.rate.up.max(r.peak.up - r.peak.up / 200);
            let busy = |f: fn(&Count) -> u64| list.iter().any(|d| d.priority && f(&d.rate) > f(&limit::BUSY));
            r.yielding.down = if busy(|c| c.down) { 10 } else { r.yielding.down.saturating_sub(1) };
            r.yielding.up = if busy(|c| c.up) { 10 } else { r.yielding.up.saturating_sub(1) };
            *lock(&g.limits) = limit::shares(&list, r.yielding, r.peak);
            if let Some(e) = lock(&g.error).take() {
                if !r.warnings.contains(&e) {
                    r.warnings.push(e);
                }
            }
        }

        // La tabla ARP recuerda a quien ya se fue; preguntar a cada uno confirma quién sigue aquí.
        if !r.probing.swap(true, Relaxed) {
            let (idx, gw, seen, flag) = (r.private.index, r.gateway, r.seen.clone(), r.probing.clone());
            let own = r.private.ipv4;
            let metered = r.meter.is_some();
            let heard: HashMap<_, _> = r.heard.iter().map(|(ip, h)| (*ip, h.1.elapsed())).collect();
            let stations = r.ap.as_ref().map(SoftAp::stations).unwrap_or_default();
            // Linux conoce a todos los asociados: el que falta se ha ido. Windows no identifica a algunos.
            let missing = (cfg!(target_os = "linux") && r.ap.is_some()).then_some(false);
            std::thread::spawn(move || {
                let mut list = net::neighbors(idx);
                list.retain(|n| {
                    n.ip.octets()[..3] == gw.octets()[..3] && n.ip != gw && Some(n.ip) != own && n.ip.octets()[3] != 255
                });
                net::poke(gw, list.iter().filter(|n| !n.permanent).map(|n| n.ip));
                for n in list {
                    // Las direcciones fijas no caducan: quien sabe si el dispositivo se fue es el Wi-Fi.
                    if present(stations.get(&n.mac).copied().or(missing), &n, metered, heard.get(&n.ip).copied()) {
                        let mut m = lock(&seen);
                        let since = m.get(&n.ip).filter(|s| s.mac == n.mac).map_or_else(now, |s| s.since);
                        m.insert(n.ip, Seen { mac: n.mac, last: Instant::now(), since });
                    }
                }
                // Los teléfonos en reposo tardan en contestar; se espera medio minuto antes de darlos por idos.
                lock(&seen).retain(|_, s| s.last.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_secs(3));
                flag.store(false, Relaxed);
            });
        }
    }

    /// Guarda un informe para pedir ayuda. Sin contraseñas, nombre de la red, ni nombres o direcciones de dispositivos.
    #[cfg(windows)]
    pub fn diagnostic(&self, version: &str) -> Res<std::path::PathBuf> {
        let path = Config::dir().join("diagnostico.txt");
        std::fs::create_dir_all(Config::dir()).map_err(|e| e.to_string())?;
        // La marca inicial hace que cualquier editor de Windows lea bien las tildes.
        let t = self.report(version).replace('\n', "\r\n");
        std::fs::write(&path, format!("\u{feff}{t}")).map_err(|e| format!("No se pudo guardar el diagnóstico: {e}"))?;
        Ok(path)
    }

    /// Texto del informe para pedir ayuda.
    pub fn report(&self, version: &str) -> String {
        let (s, c) = (self.status(), self.config());
        let os = system_version();
        let wifi = lock(&self.run).as_ref().and_then(|r| r.ap.as_ref().map(SoftAp::stations)).unwrap_or_default();
        let list = |l: &mut dyn Iterator<Item = String>| l.map(|x| format!("  {x}\n")).collect::<String>();
        let nets = list(&mut lock(&self.adapters).0.iter().filter(|a| a.up).map(|a| {
            let ip = a.ipv4.map_or("sin IP".into(), |i| i.to_string());
            format!("{} | {} | {:?} | {ip} | DNS {:?} | internet: {}", a.name, a.desc, a.kind, a.dns, a.internet)
        }));
        let warnings = list(&mut s.warnings.iter().cloned());
        let events = list(&mut lock(&self.events).iter().cloned());
        let source = if c.source == "auto" || c.source == "none" { &c.source } else { "elegido" };
        let mut t = format!("DaleWifi Hotspot {version}\n{os}\nAdministrador: {}\n\n", s.elevated);
        t += &format!("Estado: {:?}, activo {} s\nError: {}\n", s.state, s.uptime, s.error.as_deref().unwrap_or("ninguno"));
        t += &format!("Dispositivos: {}, asociados al Wi-Fi: {} de {} identificados\nVPN: {}, internet cortado: {}\nBanda: {}\n", s.clients.len(), wifi.values().filter(|on| **on).count(), wifi.len(), s.protected, s.cut, s.band.as_deref().unwrap_or("desconocida"));
        t += &format!("Ajustes: modo {:?}, origen {source}, internet {}, acceso a la PC {}, anuncios {}, solo VPN {}, DNS {}, ", c.mode, c.allow_internet, c.allow_lan, c.adblock, c.vpn_only, c.dns);
        t += &format!("rango propio {}, ahorro de datos {}, combinar {}, pausa sin internet {}, Wi-Fi sin ahorro {}\n", c.custom_range, c.metered, c.combine, c.pause_offline, c.wifi_full_power);
        t += &format!("\nAvisos:\n{warnings}\nAdaptadores:\n{nets}\nSucesos:\n{events}");
        t
    }

    pub fn status(&self) -> Status {
        let cfg = self.config();
        // Fuera de `Status {}`: ahí el candado seguiría tomado hasta el final y un segundo uso lo bloquearía todo.
        let channel = *lock(&self.channel);
        let (state, error) = lock(&self.state).clone();
        let adapters = lock(&self.adapters).0.clone();
        let egress = self.egress();
        let vpn = egress.as_ref().is_some_and(|e| e.kind == Kind::Vpn);
        let carrier = vpn
            .then(|| adapters.iter().find(|a| a.up && a.gateway.is_some() && a.kind != Kind::Vpn && a.internet).cloned())
            .flatten();
        let g = lock(&self.run);
        let r = g.as_ref();
        let label = |d: Option<&Device>, mac: &str| -> String {
            d.map(|d| if d.name.is_empty() { d.hostname.clone() } else { d.name.clone() })
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("Dispositivo {}", &mac[mac.len().saturating_sub(5)..]))
        };
        let mut clients = vec![];
        if let Some(r) = r {
            for (ip, s) in lock(&r.seen).iter() {
                let d = cfg.devices.get(&s.mac);
                let rate = r.rates.get(ip).copied().unwrap_or_default();
                clients.push(Client {
                    name: label(d, &s.mac),
                    private_mac: u8::from_str_radix(&s.mac[..2], 16).is_ok_and(|b| b & 2 != 0),
                    blocked: d.is_some_and(|d| d.blocked),
                    fixed: d.is_some_and(|d| d.fixed_ip.is_some()),
                    limited: d.is_some_and(|d| d.limited),
                    priority: d.is_some_and(|d| d.priority),
                    isolated: d.is_some_and(|d| d.isolated),
                    since: s.since,
                    down: d.map_or(0, |d| d.down),
                    up: d.map_or(0, |d| d.up),
                    down_rate: rate.down,
                    up_rate: rate.up,
                    ip: *ip,
                    mac: s.mac.clone(),
                });
            }
        }
        clients.sort_by_key(|c| c.ip);
        let mut previous: Vec<Known> = cfg
            .devices
            .iter()
            .filter(|(m, _)| !clients.iter().any(|c| &c.mac == *m))
            .map(|(m, d)| Known { name: label(Some(d), m), mac: m.clone(), last_seen: d.last_seen, blocked: d.blocked, down: d.down, up: d.up })
            .collect();
        previous.sort_by_key(|k| std::cmp::Reverse(k.last_seen));
        Status {
            state,
            error,
            warnings: r.map(|r| r.warnings.clone()).unwrap_or_default(),
            elevated: self.elevated,
            needs_restart: r.is_some_and(|r| structural(&r.cfg) != structural(&cfg)),
            sharing: r.map_or(&cfg.source, |r| &r.cfg.source) != "none",
            ssid: r.map_or(cfg.ssid.clone(), |r| r.ssid.clone()),
            password: r.map_or(cfg.password.clone(), |r| r.password.clone()),
            gateway: r.map(|r| r.gateway),
            uptime: r.map_or(0, |r| r.since.elapsed().as_secs()),
            protected: vpn,
            cut: r.map_or(&cfg.source, |r| &r.cfg.source) != "none" && cfg.vpn_only && !vpn,
            egress,
            carrier,
            adapters: adapters.into_iter().filter(|a| !matches!(a.kind, Kind::Hotspot | Kind::Virtual)).collect(),
            channel,
            band: channel.map(|c| if c <= 14 { "2,4 GHz" } else { "5 GHz" }.to_string()),
            clients,
            previous,
            down_rate: r.map_or(0, |r| r.rate.down),
            up_rate: r.map_or(0, |r| r.rate.up),
            per_device: r.is_some_and(|r| r.meter.is_some()),
            ads_blocked: self.dns.blocked.load(Relaxed),
            ad_list: self.dns.list.read().unwrap().len(),
            dns_queries: self.dns.queries.load(Relaxed),
            proxy: self
                .px
                .links
                .read()
                .unwrap()
                .iter()
                .map(|l| LinkStatus {
                    id: l.id.clone(),
                    name: l.name.clone(),
                    healthy: l.healthy(),
                    conns: l.conns.load(Relaxed),
                    bytes: l.bytes.load(Relaxed),
                })
                .collect(),
            proxy_error: lock(&self.local_proxy).1.clone(),
        }
    }
}

fn system_version() -> String {
    #[cfg(windows)]
    {
        // Solo el número: el resto llega en la codificación de la consola, con las tildes rotas.
        let t = nat::run("cmd", &["/c", "ver"]).unwrap_or_default();
        format!("Windows {}", t.trim_end_matches(']').rsplit(' ').next().unwrap_or_default())
    }
    #[cfg(target_os = "linux")]
    {
        let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let name = os.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"');
        format!("{name}, kernel {}", nat::run("uname", &["-r"]).unwrap_or_default())
    }
}

/// Red conectada con el mismo rango que tendría el hotspot: la PC no sabría por cuál de las dos salir.
fn same_range<'a>(all: &'a [Adapter], gateway: Ipv4Addr, own: &str) -> Option<&'a Adapter> {
    all.iter().find(|a| a.up && a.kind != Kind::Hotspot && a.id != own && a.ipv4.is_some_and(|i| i.octets()[..3] == gateway.octets()[..3]))
}

/// Windows solo deja un punto de acceso Wi-Fi Direct a la vez.
const OTHER_AP: &str = "Otra app ya tiene un hotspot encendido, como Connectify o la zona con cobertura inalámbrica de Windows. Detén el suyo y vuelve a iniciar este.";

/// Espera a que el sistema active el adaptador virtual y, en Windows, le ponga dirección.
fn wait_private() -> Res<Adapter> {
    for _ in 0..40 {
        let found = net::adapters()?
            .into_iter()
            // En Linux la dirección la pone después esta app.
            .find(|a| a.kind == Kind::Hotspot && a.up && (cfg!(target_os = "linux") || a.ipv4.is_some_and(|i| !i.is_link_local())));
        if let Some(a) = found {
            return Ok(a);
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    Err(format!("{OS} no activó el adaptador del hotspot. Reinicia el Wi-Fi e inténtalo otra vez."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leer_el_estado_no_bloquea() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let e = Engine::new();
            e.status();
            let _ = tx.send(e.status().state);
        });
        assert!(rx.recv_timeout(Duration::from_secs(20)).is_ok_and(|s| s == State::Stopped));
    }
    #[test]
    fn el_rango_no_puede_ser_el_de_otra_red() {
        let ipv4 = Some(Ipv4Addr::new(192, 168, 50, 20));
        let home = Adapter { id: "w".into(), index: 1, name: "Wi-Fi".into(), desc: String::new(), kind: Kind::Wifi, up: true, ipv4, gateway: None, dns: vec![], internet: true };
        let all = [home];
        assert!(same_range(&all, Ipv4Addr::new(192, 168, 50, 1), "").is_some());
        assert!(same_range(&all, Ipv4Addr::new(192, 168, 51, 1), "").is_none());
        // El propio adaptador del modo por cable no cuenta.
        assert!(same_range(&all, Ipv4Addr::new(192, 168, 50, 1), "w").is_none());
    }
    #[test]
    fn sin_compartir_el_proxy_queda_cerrado() {
        let e = Engine::new();
        for (source, open) in [("auto", true), ("none", false)] {
            *lock(&e.cfg) = Config { source: source.into(), ..Default::default() };
            e.apply_live();
            assert_eq!(e.px.access.read().unwrap().open, open, "{source}");
        }
    }
    #[test]
    fn quien_se_va_sale_de_la_lista() {
        let n = |reachable, permanent| net::Neighbor { ip: Ipv4Addr::new(192, 168, 137, 11), mac: String::new(), reachable, permanent };
        let ago = |s| Some(Duration::from_secs(s));
        // Lo que dice el Wi-Fi manda.
        assert!(!present(Some(false), &n(true, true), true, ago(1)));
        assert!(present(Some(true), &n(false, false), true, None));
        // Sin identificar, la dirección fijada solo vale con datos recientes.
        assert!(present(None, &n(false, true), true, ago(60)));
        assert!(!present(None, &n(false, true), true, ago(601)));
        assert!(!present(None, &n(false, true), true, None));
        // Sin medidor no hay forma de saberlo: se conserva.
        assert!(present(None, &n(false, true), false, None));
        assert!(present(None, &n(true, false), true, None));
    }
    #[test]
    fn nombre_del_repetidor_cabe() {
        assert_eq!(repeater_name("Casa", false), "Casa-EXT");
        assert_eq!(repeater_name("Casa", true), "Casa");
        let n = repeater_name(&"ñ".repeat(16), false);
        assert!(n.len() <= 32 && n.ends_with("-EXT"));
    }
    #[test]
    fn detecta_cambios_que_exigen_reiniciar() {
        let a = Config::default();
        assert!(structural(&a) == structural(&Config { adblock: true, vpn_only: true, dns: "google".into(), ..a.clone() }));
        assert!(structural(&a) != structural(&Config { ssid: "otra".into(), ..a.clone() }));
    }
}
