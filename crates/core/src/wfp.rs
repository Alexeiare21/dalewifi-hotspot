//! Reglas sobre los dispositivos con la Windows Filtering Platform.
//! Medido en Windows 11: lo que sale por WinNAT no pasa por ninguna capa con direcciones IP. Solo se puede
//! cortar en las tramas (un dispositivo entero) o en las conexiones que llegan a la propia PC.
//! Las reglas de reenvío quedan para ICS y para cuando no hay NAT.
//! La sesión es dinámica: si la app se cierra, Windows retira las reglas.
use crate::Res;
use std::{ffi::c_void, net::Ipv4Addr};
use windows::{
    core::{GUID, HSTRING, PCWSTR, PWSTR},
    Win32::{Foundation::HANDLE, NetworkManagement::WindowsFilteringPlatform::*},
};

/// Los límites de velocidad cambian muchas veces por segundo y van aparte de la política.
const LIMITS: GUID = GUID::from_u128(0x2b7f6a51_0d3e_4c8a_8f14_93c5e2a7d6b0 + cfg!(debug_assertions) as u128); // las pruebas conviven con la app abierta
const SUBLAYER: GUID = GUID::from_u128(0x6c1f0f3e_52a4_4d0c_9b7e_5a1d7f3e9c21);

#[derive(Clone, PartialEq, Debug)]
pub enum Cond {
    FromIf(u32),
    ToIf(u32),
    /// Tramas IP que llegan del dispositivo, por dirección física. Van solas en su regla.
    FromMac([u8; 6]),
    ToMac([u8; 6]),
    /// Todas las tramas IP que llegan por esta interfaz.
    FramesFrom(u32),
    /// Solo IPv6, que el hotspot no comparte pero sí llega a la PC.
    V6FromMac([u8; 6]),
    V6From(u32),
    /// Conexión desde estas direcciones a un programa de la PC.
    ToPc(Ipv4Addr, u8),
    PcPort(u16),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Rule {
    pub weight: u8,
    pub permit: bool,
    pub conds: Vec<Cond>,
}

pub struct Policy<'a> {
    pub private_if: u32,
    pub allow_internet: bool,
    /// Conectarse a los programas y carpetas de la PC.
    pub allow_pc: bool,
    pub vpn_only: bool,
    /// Interfaz VPN que lleva ahora la ruta a internet.
    pub vpn_if: Option<u32>,
    pub blocked: &'a [[u8; 6]],
    /// Sin acceso a la PC aunque los demás lo tengan.
    pub isolated: &'a [([u8; 6], Ipv4Addr)],
    pub gateway: Ipv4Addr,
    /// Puerto del combinador, si está activo.
    pub proxy: Option<u16>,
}

/// DNS y DHCP: sin ellos un dispositivo no navega.
const NEEDED: [u16; 2] = [53, 67];

/// Traduce la política a reglas. Gana la de mayor peso.
pub fn rules(p: &Policy) -> Vec<Rule> {
    let from = Cond::FromIf(p.private_if);
    let mut r = vec![];
    for mac in p.blocked {
        r.push(Rule { weight: 15, permit: false, conds: vec![Cond::FromMac(*mac)] });
        r.push(Rule { weight: 15, permit: false, conds: vec![Cond::ToMac(*mac)] });
    }
    if p.allow_internet && p.vpn_only && p.vpn_if.is_none() {
        r.push(Rule { weight: 15, permit: false, conds: vec![Cond::FramesFrom(p.private_if)] });
    }
    for (mac, ip) in p.isolated {
        // Sin el combinador, que da acceso a la red local.
        for port in NEEDED {
            r.push(Rule { weight: 14, permit: true, conds: vec![Cond::ToPc(*ip, 32), Cond::PcPort(port)] });
        }
        r.push(Rule { weight: 13, permit: false, conds: vec![Cond::ToPc(*ip, 32)] });
        r.push(Rule { weight: 13, permit: false, conds: vec![Cond::V6FromMac(*mac)] });
    }
    if !p.allow_pc {
        for port in NEEDED.into_iter().chain(p.proxy) {
            r.push(Rule { weight: 12, permit: true, conds: vec![Cond::ToPc(p.gateway, 24), Cond::PcPort(port)] });
        }
        r.push(Rule { weight: 11, permit: false, conds: vec![Cond::ToPc(p.gateway, 24)] });
        r.push(Rule { weight: 11, permit: false, conds: vec![Cond::V6From(p.private_if)] });
    }
    if !p.allow_internet {
        r.push(Rule { weight: 10, permit: false, conds: vec![from] });
    } else if p.vpn_only {
        if let Some(v) = p.vpn_if {
            r.push(Rule { weight: 9, permit: true, conds: vec![from.clone(), Cond::ToIf(v)] });
        }
        r.push(Rule { weight: 8, permit: false, conds: vec![from] });
    }
    r
}

pub struct Wfp {
    engine: HANDLE,
    layer: GUID,
    ids: Vec<u64>,
    current: Vec<Rule>,
}
// El manejador del motor WFP puede usarse desde cualquier hilo.
unsafe impl Send for Wfp {}

fn check(what: &str, e: u32) -> Res<()> {
    if e == 0 {
        Ok(())
    } else {
        Err(format!("Filtro de red, {what}: error 0x{e:08X}"))
    }
}

impl Wfp {
    pub fn open() -> Res<Wfp> {
        Self::with(SUBLAYER)
    }

    pub fn open_limits() -> Res<Wfp> {
        Self::with(LIMITS)
    }

    /// Subcapa aparte para las pruebas, compatible con la app abierta.
    #[doc(hidden)]
    pub fn open_test() -> Res<Wfp> {
        Self::with(GUID::from_u128(0x7e01c9d2_3b54_4f6e_9a27_d18c40b5e363))
    }

    fn with(layer: GUID) -> Res<Wfp> {
        unsafe {
            let session = FWPM_SESSION0 { flags: FWPM_SESSION_FLAG_DYNAMIC, ..Default::default() };
            let mut engine = HANDLE::default();
            // 10 = RPC_C_AUTHN_WINNT
            check("abrir", FwpmEngineOpen0(PCWSTR::null(), 10, None, Some(&session), &mut engine))?;
            let w = Wfp { engine, layer, ids: vec![], current: vec![] };
            let mut name: Vec<u16> = "DaleWifi Hotspot\0".encode_utf16().collect();
            let mut sub = FWPM_SUBLAYER0 { subLayerKey: layer, weight: 0xFFF0, ..Default::default() };
            sub.displayData.name = PWSTR(name.as_mut_ptr());
            check("subcapa", FwpmSubLayerAdd0(engine, &sub, None))?;
            Ok(w)
        }
    }

    /// Sustituye todas las reglas en una sola transacción, sin instantes sin protección.
    pub fn apply(&mut self, rules: &[Rule]) -> Res<()> {
        if self.current == rules && self.ids.is_empty() == rules.is_empty() {
            return Ok(());
        }
        unsafe {
            check("transacción", FwpmTransactionBegin0(self.engine, 0))?;
            let run = || -> Res<Vec<u64>> {
                for id in &self.ids {
                    check("retirar", FwpmFilterDeleteById0(self.engine, *id))?;
                }
                rules.iter().map(|r| self.add(r)).collect::<Res<Vec<_>>>().map(|v| v.concat())
            };
            match run().and_then(|ids| check("confirmar", FwpmTransactionCommit0(self.engine)).map(|_| ids)) {
                Ok(ids) => {
                    self.ids = ids;
                    self.current = rules.to_vec();
                    Ok(())
                }
                Err(e) => {
                    FwpmTransactionAbort0(self.engine);
                    Err(e)
                }
            }
        }
    }

    unsafe fn add(&self, r: &Rule) -> Res<Vec<u64>> {
        if let [c @ (Cond::FromMac(_) | Cond::ToMac(_) | Cond::FramesFrom(_) | Cond::V6FromMac(_) | Cond::V6From(_))] = &r.conds[..] {
            return self.frames(c, r);
        }
        let local = r.conds.iter().any(|c| matches!(c, Cond::ToPc(..)));
        // Capacidad fija: las condiciones guardan punteros a estos elementos.
        let mut nets: Vec<FWP_V4_ADDR_AND_MASK> = Vec::with_capacity(r.conds.len());
        let mut conds = vec![];
        for c in &r.conds {
            let mut f = FWPM_FILTER_CONDITION0 { matchType: FWP_MATCH_EQUAL, ..Default::default() };
            match c {
                Cond::ToPc(ip, len) => {
                    f.fieldKey = FWPM_CONDITION_IP_REMOTE_ADDRESS;
                    nets.push(FWP_V4_ADDR_AND_MASK { addr: u32::from(*ip), mask: u32::MAX << (32 - *len as u32) });
                    f.conditionValue.r#type = FWP_V4_ADDR_MASK;
                    f.conditionValue.Anonymous.v4AddrMask = nets.last_mut().unwrap();
                }
                Cond::PcPort(p) => {
                    f.fieldKey = FWPM_CONDITION_IP_LOCAL_PORT;
                    f.conditionValue.r#type = FWP_UINT16;
                    f.conditionValue.Anonymous.uint16 = *p;
                }
                Cond::FromIf(i) | Cond::ToIf(i) => {
                    f.fieldKey = if matches!(c, Cond::FromIf(_)) {
                        FWPM_CONDITION_SOURCE_INTERFACE_INDEX
                    } else {
                        FWPM_CONDITION_DESTINATION_INTERFACE_INDEX
                    };
                    f.conditionValue.r#type = FWP_UINT32;
                    f.conditionValue.Anonymous.uint32 = *i;
                }
                Cond::FromMac(_) | Cond::ToMac(_) | Cond::FramesFrom(_) | Cond::V6FromMac(_) | Cond::V6From(_) => return Err("Filtro de red: condición mal combinada.".into()),
            }
            conds.push(f);
        }
        let layer = if local { FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4 } else { FWPM_LAYER_IPFORWARD_V4 };
        self.filter(layer, r.weight, r.permit, &mut conds).map(|i| vec![i])
    }

    /// Regla sobre tramas. Deja pasar ARP, que confirma quién sigue conectado.
    unsafe fn frames(&self, who: &Cond, r: &Rule) -> Res<Vec<u64>> {
        let mut c = [FWPM_FILTER_CONDITION0 { matchType: FWP_MATCH_EQUAL, ..Default::default() }; 2];
        let mut m = FWP_BYTE_ARRAY6::default();
        match who {
            Cond::FromMac(a) | Cond::ToMac(a) | Cond::V6FromMac(a) => {
                m.byteArray6 = *a;
                c[0].fieldKey = FWPM_CONDITION_MAC_REMOTE_ADDRESS;
                c[0].conditionValue.r#type = FWP_BYTE_ARRAY6_TYPE;
                c[0].conditionValue.Anonymous.byteArray6 = &mut m;
            }
            Cond::FramesFrom(i) | Cond::V6From(i) => {
                c[0].fieldKey = FWPM_CONDITION_INTERFACE_INDEX;
                c[0].conditionValue.r#type = FWP_UINT32;
                c[0].conditionValue.Anonymous.uint32 = *i;
            }
            _ => return Err("Filtro de red: condición no válida.".into()),
        }
        c[1].fieldKey = FWPM_CONDITION_ETHER_TYPE;
        c[1].conditionValue.r#type = FWP_UINT16;
        let layer = if matches!(who, Cond::ToMac(_)) { FWPM_LAYER_OUTBOUND_MAC_FRAME_ETHERNET } else { FWPM_LAYER_INBOUND_MAC_FRAME_ETHERNET };
        // IPv4 e IPv6
        let types: &[u16] = if matches!(who, Cond::V6FromMac(_) | Cond::V6From(_)) { &[0x86DD] } else { &[0x0800, 0x86DD] };
        types
            .iter()
            .map(|t| {
                c[1].conditionValue.Anonymous.uint16 = *t;
                self.filter(layer, r.weight, r.permit, &mut c)
            })
            .collect()
    }

    /// Silencia el DHCP de Windows en `addrs` para que solo responda el de esta app.
    pub fn mute_system_dhcp(&self, addrs: &[Ipv4Addr]) -> Res<()> {
        unsafe {
            let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
            let mut blob: *mut FWP_BYTE_BLOB = std::ptr::null_mut();
            let path = HSTRING::from(format!("{root}\\System32\\svchost.exe"));
            check("svchost", FwpmGetAppIdFromFileName0(&path, &mut blob))?;
            let mut c = [FWPM_FILTER_CONDITION0 { matchType: FWP_MATCH_EQUAL, ..Default::default() }; 3];
            c[0].fieldKey = FWPM_CONDITION_ALE_APP_ID;
            c[0].conditionValue.r#type = FWP_BYTE_BLOB_TYPE;
            c[0].conditionValue.Anonymous.byteBlob = blob;
            c[1].fieldKey = FWPM_CONDITION_IP_LOCAL_PORT;
            c[1].conditionValue.r#type = FWP_UINT16;
            c[1].conditionValue.Anonymous.uint16 = 67;
            c[2].fieldKey = FWPM_CONDITION_IP_LOCAL_ADDRESS;
            c[2].conditionValue.r#type = FWP_UINT32;
            // Un mensaje de difusión llega con la dirección de difusión como destino local.
            let r = addrs.iter().chain([&Ipv4Addr::BROADCAST]).try_for_each(|a| {
                c[2].conditionValue.Anonymous.uint32 = u32::from(*a);
                self.filter(FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4, 15, false, &mut c).map(drop)
            });
            FwpmFreeMemory0(&mut blob as *mut _ as *mut *mut c_void);
            r
        }
    }

    unsafe fn filter(&self, layer: GUID, weight: u8, permit: bool, c: &mut [FWPM_FILTER_CONDITION0]) -> Res<u64> {
        let mut name: Vec<u16> = "DaleWifi Hotspot\0".encode_utf16().collect();
        let mut f = FWPM_FILTER0 {
            layerKey: layer,
            subLayerKey: self.layer,
            numFilterConditions: c.len() as u32,
            filterCondition: c.as_mut_ptr(),
            ..Default::default()
        };
        f.displayData.name = PWSTR(name.as_mut_ptr());
        f.weight.r#type = FWP_UINT8;
        f.weight.Anonymous.uint8 = weight;
        f.action.r#type = if permit { FWP_ACTION_PERMIT } else { FWP_ACTION_BLOCK };
        let mut id = 0;
        check("regla", FwpmFilterAdd0(self.engine, &f, None, Some(&mut id)))?;
        Ok(id)
    }
}

impl Drop for Wfp {
    fn drop(&mut self) {
        unsafe { FwpmEngineClose0(self.engine) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MAC: [u8; 6] = [2, 0, 0, 0, 0, 7];
    const PHONE: Ipv4Addr = Ipv4Addr::new(192, 168, 137, 20);
    const OTHER: Ipv4Addr = Ipv4Addr::new(192, 168, 137, 21);
    fn policy() -> Policy<'static> {
        let gateway = Ipv4Addr::new(192, 168, 137, 2);
        Policy { private_if: 1, allow_internet: true, allow_pc: true, vpn_only: false, vpn_if: None, blocked: &[], isolated: &[], gateway, proxy: None }
    }
    /// Decide como Windows, por peso, si `ip` puede conectarse a `port` de la PC.
    fn reaches_pc(r: &[Rule], ip: Ipv4Addr, port: u16) -> bool {
        let mut v: Vec<_> = r.iter().filter(|r| matches!(r.conds[0], Cond::ToPc(..))).collect();
        v.sort_by_key(|r| std::cmp::Reverse(r.weight));
        v.iter()
            .find(|r| {
                r.conds.iter().all(|c| match c {
                    Cond::ToPc(n, l) => u64::from(u32::from(ip) ^ u32::from(*n)) >> (32 - *l) == 0,
                    Cond::PcPort(p) => *p == port,
                    _ => false,
                })
            })
            .is_none_or(|r| r.permit)
    }
    fn blocks(r: &[Rule], c: Cond) -> bool {
        r.iter().any(|r| !r.permit && r.conds == [c.clone()])
    }
    #[test]
    fn corte_si_cae_la_vpn() {
        let on = rules(&Policy { vpn_only: true, vpn_if: Some(9), ..policy() });
        assert!(!blocks(&on, Cond::FramesFrom(1)));
        assert!(blocks(&rules(&Policy { vpn_only: true, ..policy() }), Cond::FramesFrom(1)));
        assert!(!blocks(&rules(&policy()), Cond::FramesFrom(1)));
    }
    #[test]
    fn acceso_a_la_pc() {
        assert!(reaches_pc(&rules(&policy()), PHONE, 445));
        let r = rules(&Policy { allow_pc: false, proxy: Some(1080), ..policy() });
        assert!(!reaches_pc(&r, PHONE, 445));
        assert!([53, 67, 1080].iter().all(|p| reaches_pc(&r, PHONE, *p)));
        assert!(blocks(&r, Cond::V6From(1)));
    }
    #[test]
    fn dispositivo_bloqueado() {
        let r = rules(&Policy { blocked: &[MAC], ..policy() });
        assert!(blocks(&r, Cond::FromMac(MAC)) && blocks(&r, Cond::ToMac(MAC)));
    }
    #[test]
    fn dispositivo_aislado() {
        let r = rules(&Policy { isolated: &[(MAC, PHONE)], proxy: Some(1080), ..policy() });
        assert!(!reaches_pc(&r, PHONE, 445) && !reaches_pc(&r, PHONE, 1080));
        assert!(reaches_pc(&r, PHONE, 53));
        assert!(reaches_pc(&r, OTHER, 445));
        assert!(blocks(&r, Cond::V6FromMac(MAC)));
    }
}
