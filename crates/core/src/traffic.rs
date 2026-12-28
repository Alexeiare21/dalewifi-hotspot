//! Contadores por dispositivo con el monitor de paquetes de Windows (`pktmonapi.dll`).
//! Un socket RAW solo ve lo que va dirigido a la PC, no lo que reenvía a internet.
use crate::{lock, Res};
use std::{
    collections::HashMap,
    ffi::c_void,
    net::Ipv4Addr,
    sync::{Arc, Mutex},
};
use windows::{
    core::{s, w, HRESULT, PCSTR, PCWSTR},
    Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Count {
    pub down: u64,
    pub up: u64,
}

pub type Counts = Arc<Mutex<HashMap<Ipv4Addr, Count>>>;
type Handle = *mut c_void;

/// `PACKETMONITOR_STREAM_DATA_DESCRIPTOR`
#[repr(C)]
struct Data {
    data: *const u8,
    size: u32,
    metadata: u32,
    packet: u32,
    length: u32,
    missed_write: u32,
    missed_read: u32,
}

/// `PACKETMONITOR_REALTIME_STREAM_CONFIGURATION`
#[repr(C)]
struct StreamConfig {
    context: *const c_void,
    event: Option<unsafe extern "system" fn(*const c_void, *const c_void, u32)>,
    data: Option<unsafe extern "system" fn(*const c_void, *const Data)>,
    buffer: u16,
    truncate: u16,
}

struct Api {
    init: unsafe extern "system" fn(u32, *const c_void, *mut Handle) -> HRESULT,
    uninit: unsafe extern "system" fn(Handle),
    sources: unsafe extern "system" fn(Handle, u32, u8, usize, *mut usize, *mut c_void) -> HRESULT,
    session: unsafe extern "system" fn(Handle, PCWSTR, *mut Handle) -> HRESULT,
    add: unsafe extern "system" fn(Handle, *const c_void) -> HRESULT,
    stream: unsafe extern "system" fn(Handle, *const StreamConfig, *mut Handle) -> HRESULT,
    attach: unsafe extern "system" fn(Handle, Handle) -> HRESULT,
    active: unsafe extern "system" fn(Handle, u8) -> HRESULT,
    close_stream: unsafe extern "system" fn(Handle),
    close_session: unsafe extern "system" fn(Handle),
}

impl Api {
    fn load() -> Res<Api> {
        unsafe {
            let lib = LoadLibraryExW(w!("pktmonapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| e.to_string())?;
            let f = |n: PCSTR| GetProcAddress(lib, n).ok_or_else(|| "función ausente".to_string());
            // Las firmas son las que publica Microsoft para PacketMonitor.h.
            macro_rules! get {
                ($n:literal) => {
                    std::mem::transmute(f(s!($n))?)
                };
            }
            Ok(Api {
                init: get!("PacketMonitorInitialize"),
                uninit: get!("PacketMonitorUninitialize"),
                sources: get!("PacketMonitorEnumDataSources"),
                session: get!("PacketMonitorCreateLiveSession"),
                add: get!("PacketMonitorAddSingleDataSourceToSession"),
                stream: get!("PacketMonitorCreateRealtimeStream"),
                attach: get!("PacketMonitorAttachOutputToSession"),
                active: get!("PacketMonitorSetSessionActive"),
                close_stream: get!("PacketMonitorCloseRealtimeStream"),
                close_session: get!("PacketMonitorCloseSessionHandle"),
            })
        }
    }
}

struct Sink {
    gateway: Ipv4Addr,
    /// El mismo paquete puede verse en varios puntos del adaptador: cada uno lleva su cuenta.
    points: Mutex<HashMap<(u16, u16), HashMap<Ipv4Addr, Count>>>,
    counts: Counts,
    /// Formatos recibidos y no reconocidos, con el inicio del último, para diagnóstico.
    other: Mutex<HashMap<(u16, u16, u16), (u64, Vec<u8>)>>,
}

impl Sink {
    fn packet(&self, point: (u16, u16), kind: u16, p: &[u8]) {
        let ip = match ipv4(kind, p) {
            Some(ip) => ip,
            None => {
                let mut o = lock(&self.other);
                let e = o.entry((point.0, point.1, kind)).or_default();
                *e = (e.0 + 1, p[..p.len().min(48)].to_vec());
                return;
            }
        };
        let mut all = lock(&self.points);
        let m = all.entry(point).or_default();
        let Some(who) = account(ip, self.gateway, m) else { return };
        let mine = m[&who];
        drop(all);
        let mut c = lock(&self.counts);
        let t = c.entry(who).or_default();
        t.down = t.down.max(mine.down);
        t.up = t.up.max(mine.up);
    }
}

unsafe extern "system" fn on_data(ctx: *const c_void, d: *const Data) {
    let (sink, d) = (&*(ctx as *const Sink), &*d);
    let (m, p, n) = (d.metadata as usize, d.packet as usize, d.length as usize);
    if d.data.is_null() || m + 20 > d.size as usize || p >= d.size as usize {
        return;
    }
    let all = std::slice::from_raw_parts(d.data, d.size as usize);
    let short = |i: usize| u16::from_ne_bytes([all[m + i], all[m + i + 1]]);
    // PACKETMONITOR_STREAM_METADATA: tipo en 14, componente en 16, punto en 18.
    sink.packet((short(16), short(18)), short(14), &all[p..(p + n).min(all.len())]);
}
unsafe extern "system" fn on_event(_: *const c_void, _: *const c_void, _: u32) {}

pub struct Meter {
    api: Api,
    handle: Handle,
    session: Handle,
    stream: Handle,
    pub counts: Counts,
    /// Se libera después de cerrar el flujo, que guarda un puntero a él.
    sink: Box<Sink>,
}
// Los manejadores no están ligados al hilo que los crea.
unsafe impl Send for Meter {}

/// Localiza el paquete IPv4 dentro de lo que entrega el adaptador.
fn ipv4(kind: u16, p: &[u8]) -> Option<&[u8]> {
    match kind {
        1 => (p.get(12..14)? == [8, 0]).then(|| &p[14..]),
        // Trama 802.11 de datos, sin cifrar en este punto: cabecera, LLC/SNAP e IP.
        2 => {
            let (a, b) = (*p.first()?, *p.get(1)?);
            if a & 0x0C != 0x08 {
                return None;
            }
            let qos = if a & 0x80 != 0 { 2 + if b & 0x80 != 0 { 4 } else { 0 } } else { 0 };
            let four = if b & 3 == 3 { 6 } else { 0 };
            let at = 24 + four + qos;
            (p.get(at..at + 8)? == [0xAA, 0xAA, 3, 0, 0, 0, 8, 0]).then(|| &p[at + 8..])
        }
        3 => Some(p),
        _ => None,
    }
}

/// Suma el paquete a su dispositivo y dice cuál es.
fn account(p: &[u8], gw: Ipv4Addr, m: &mut HashMap<Ipv4Addr, Count>) -> Option<Ipv4Addr> {
    if p.len() < 20 || p[0] >> 4 != 4 {
        return None;
    }
    let len = u16::from_be_bytes([p[2], p[3]]) as u64;
    let ip = |i: usize| Ipv4Addr::new(p[i], p[i + 1], p[i + 2], p[i + 3]);
    let (src, dst) = (ip(12), ip(16));
    let client = |x: Ipv4Addr| x != gw && x.octets()[..3] == gw.octets()[..3] && x.octets()[3] != 255;
    if client(src) {
        m.entry(src).or_default().up += len;
        return Some(src);
    }
    if client(dst) {
        m.entry(dst).or_default().down += len;
        return Some(dst);
    }
    None
}

fn guid_bytes(id: &str) -> Option<[u8; 16]> {
    let h: String = id.chars().filter(char::is_ascii_hexdigit).collect();
    let v = u128::from_str_radix(&h, 16).ok().filter(|_| h.len() == 32)?;
    let g = windows::core::GUID::from_u128(v);
    let mut b = [0; 16];
    b[..4].copy_from_slice(&g.data1.to_le_bytes());
    b[4..6].copy_from_slice(&g.data2.to_le_bytes());
    b[6..8].copy_from_slice(&g.data3.to_le_bytes());
    b[8..].copy_from_slice(&g.data4);
    Some(b)
}

impl Meter {
    /// `id` es el GUID del adaptador; `mac` sirve si Windows no publica el GUID.
    pub fn start(gateway: Ipv4Addr, id: &str, mac: &[u8]) -> Res<Meter> {
        let fail = |what: &str, h: HRESULT| h.ok().map_err(|e| format!("Medidor de tráfico, {what}: {e}"));
        let api = Api::load().map_err(|e| format!("Medidor de tráfico: {e}"))?;
        let counts: Counts = Default::default();
        let null = std::ptr::null_mut();
        let sink = Box::new(Sink { gateway, points: Default::default(), counts: counts.clone(), other: Default::default() });
        let mut m = Meter { api, handle: null, session: null, stream: null, counts, sink };
        unsafe {
            fail("abrir", (m.api.init)(0x0001_0000, null, &mut m.handle))?;
            fail("sesión", (m.api.session)(m.handle, w!("DaleWifi Hotspot"), &mut m.session))?;
            let mut need = 0usize;
            let _ = (m.api.sources)(m.handle, 1, 1, 0, &mut need, null);
            let mut buf = vec![0u64; need / 8 + 512];
            let cap = buf.len() * 8;
            fail("adaptadores", (m.api.sources)(m.handle, 1, 1, cap, &mut need, buf.as_mut_ptr() as _))?;
            let base = buf.as_ptr() as usize;
            let n = (*(base as *const u32) as usize).min((cap - 8) / 8);
            let ptrs: Vec<usize> = (0..n).map(|i| *((base + 8 + i * 8) as *const usize)).filter(|p| (base..base + cap).contains(p)).collect();
            // El tamaño de cada ficha no está documentado: se deduce de la separación entre ellas.
            let stride = ptrs.windows(2).filter_map(|w| w[1].checked_sub(w[0])).min().unwrap_or(1024);
            let guid = guid_bytes(id);
            let has = |p: usize, x: &[u8]| {
                let len = stride.min(base + cap - p);
                !x.is_empty() && std::slice::from_raw_parts(p as *const u8, len).windows(x.len()).any(|w| w == x)
            };
            let found = ptrs
                .iter()
                // En los adaptadores con dirección física, esta pisa los seis primeros bytes del GUID.
                .find(|p| guid.is_some_and(|g| has(**p, &g[6..])))
                .or_else(|| ptrs.iter().find(|p| has(**p, mac)))
                .ok_or_else(|| format!("Medidor de tráfico: el adaptador no aparece entre {n}."))?;
            fail("adaptador", (m.api.add)(m.session, *found as *const c_void))?;
            let c = StreamConfig { context: &*m.sink as *const Sink as _, event: Some(on_event), data: Some(on_data), buffer: 10, truncate: 64 };
            fail("flujo", (m.api.stream)(m.handle, &c, &mut m.stream))?;
            fail("conectar", (m.api.attach)(m.session, m.stream))?;
            fail("activar", (m.api.active)(m.session, 1))?;
        }
        Ok(m)
    }

    /// Puntos de medida vistos, para diagnóstico.
    pub fn points(&self) -> String {
        format!("{:?} otros {:02X?}", lock(&self.sink.points), lock(&self.sink.other))
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                let _ = (self.api.active)(self.session, 0);
            }
            if !self.stream.is_null() {
                (self.api.close_stream)(self.stream);
            }
            if !self.session.is_null() {
                (self.api.close_session)(self.session);
            }
            if !self.handle.is_null() {
                (self.api.uninit)(self.handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encuentra_ip_en_tramas_wifi() {
        // Cabecera capturada en un hotspot real.
        let mut p = vec![0x08, 0x02, 0x00, 0x80, 0xFA, 0x72, 0x3F, 0x42, 0x76, 0x97, 0xC6, 0xBF, 0xBE, 0x54, 0x42, 0x48];
        p.extend([0xC6, 0xBF, 0xBE, 0x54, 0x42, 0x48, 0, 0, 0xAA, 0xAA, 3, 0, 0, 0, 8, 0, 0x45, 0, 0, 0x3C]);
        assert_eq!(ipv4(2, &p), Some(&[0x45, 0, 0, 0x3C][..]));
        p[0] = 0x88;
        p.splice(24..24, [0, 0]);
        assert_eq!(ipv4(2, &p), Some(&[0x45, 0, 0, 0x3C][..]));
        assert!((0..p.len()).all(|n| ipv4(2, &p[..n]).is_none_or(|x| x.len() < 5)));
        assert_eq!(ipv4(1, &p[..5]), None);
    }
    #[test]
    fn suma_subida_y_bajada() {
        let gw = Ipv4Addr::new(192, 168, 137, 1);
        let mut m = HashMap::new();
        let mut p = [0u8; 20];
        p[0] = 0x45;
        p[2..4].copy_from_slice(&1000u16.to_be_bytes());
        p[12..16].copy_from_slice(&[192, 168, 137, 9]);
        p[16..20].copy_from_slice(&[8, 8, 8, 8]);
        account(&p, gw, &mut m);
        p.copy_within(12..16, 16);
        p[12..16].copy_from_slice(&[8, 8, 8, 8]);
        account(&p, gw, &mut m);
        account(&p, gw, &mut m);
        assert_eq!(m[&Ipv4Addr::new(192, 168, 137, 9)], Count { down: 2000, up: 1000 });
        assert_eq!(m.len(), 1);
    }
}
