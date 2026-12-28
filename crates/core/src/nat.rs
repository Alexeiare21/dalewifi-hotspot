//! NAT, cortafuegos del host y tareas de Windows que solo se exponen por PowerShell o netsh.
use crate::{net, net::Adapter, Res};
use std::{net::Ipv4Addr, os::windows::process::CommandExt, process::Command};

const NO_WINDOW: u32 = 0x0800_0000;
const NAME: &str = "DaleWifi";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    WinNat,
    Ics,
}

pub fn run(cmd: &str, args: &[&str]) -> Res<String> {
    let o = Command::new(cmd).args(args).creation_flags(NO_WINDOW).output().map_err(|e| format!("{cmd}: {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        let mut t = String::from_utf8_lossy(&o.stderr).trim().to_string();
        if t.is_empty() {
            t = String::from_utf8_lossy(&o.stdout).trim().to_string();
        }
        Err(t.lines().next().unwrap_or("error desconocido").to_string())
    }
}

fn ps(script: &str) -> Res<String> {
    let s = format!("$ErrorActionPreference='Stop';try{{{script}}}catch{{[Console]::Error.WriteLine($_.Exception.Message);exit 1}}");
    run("powershell", &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &s])
}

pub fn elevated() -> bool {
    use windows::Win32::{Foundation::*, Security::*, System::Threading::*};
    unsafe {
        let mut t = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).is_err() {
            return false;
        }
        let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
        let r = GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as _), std::mem::size_of_val(&e) as u32, &mut n);
        let _ = CloseHandle(t);
        r.is_ok() && e.TokenIsElevated != 0
    }
}

const REMOVE: &str = "Get-NetNat -Name DaleWifi -ErrorAction SilentlyContinue | Remove-NetNat -Confirm:$false;";

fn winnat(gateway: Ipv4Addr) -> Res<()> {
    let [a, b, c, _] = gateway.octets();
    ps(&format!(
        "{REMOVE} New-NetNat -Name {NAME} -InternalIPInterfaceAddressPrefix '{a}.{b}.{c}.0/24' | Out-Null"
    ))
    .map(drop)
}

/// Conexión compartida a Internet. Solo admite un origen y siempre usa 192.168.137.1.
pub fn ics(public: &str, private: &str) -> Res<()> {
    ps(&format!(
        "$m=New-Object -ComObject HNetCfg.HNetShare;$pub=$null;$prv=$null;\
         foreach($c in $m.EnumEveryConnection){{$g=$m.NetConnectionProps($c).Guid;\
         if($g -eq '{public}'){{$pub=$m.INetSharingConfigurationForINetConnection($c)}}\
         if($g -eq '{private}'){{$prv=$m.INetSharingConfigurationForINetConnection($c)}}}}\
         if(!$pub -or !$prv){{throw 'Windows no permite compartir este adaptador'}}\
         $pub.EnableSharing(0);$prv.EnableSharing(1)"
    ))
    .map(drop)
}

fn ics_off(ids: &[&str]) {
    let list = ids.iter().map(|i| format!("'{i}'")).collect::<Vec<_>>().join(",");
    let _ = ps(&format!(
        "$m=New-Object -ComObject HNetCfg.HNetShare;foreach($c in $m.EnumEveryConnection){{\
         if(@({list}) -contains $m.NetConnectionProps($c).Guid){{\
         $s=$m.INetSharingConfigurationForINetConnection($c);if($s.SharingEnabled){{$s.DisableSharing()}}}}}}"
    ));
}

/// Prueba primero WinNAT, que sigue sola los cambios de ruta de la VPN, y recurre a ICS si falta.
pub fn enable(gateway: Ipv4Addr, egress: Option<&Adapter>, private: &str, j: &mut Journal) -> Res<Kind> {
    let first = match winnat(gateway) {
        Ok(()) => return Ok(Kind::WinNat),
        Err(e) => e,
    };
    let e = egress.ok_or("No hay conexión a internet para compartir.")?;
    if gateway != Ipv4Addr::new(192, 168, 137, 1) {
        return Err(format!("NAT de Windows no disponible ({first}). Sin él no se puede usar un rango propio ni modo cableado."));
    }
    ics(&e.id, private).map_err(|s| format!("No se pudo activar NAT ({first}) ni ICS ({s})."))?;
    j.ics = vec![e.id.clone(), private.into()];
    Ok(Kind::Ics)
}

pub fn disable(kind: Kind, j: &mut Journal) {
    match kind {
        Kind::WinNat => drop(ps(REMOVE)),
        Kind::Ics => ics_off(&std::mem::take(&mut j.ics).iter().map(String::as_str).collect::<Vec<_>>()),
    }
}

/// La salida a internet cambió de red. WinNAT la sigue solo; ICS hay que moverlo.
pub fn moved(kind: Kind, egress: &Adapter, private: &str, j: &mut Journal) -> Res<()> {
    if kind == Kind::Ics {
        j.ics = vec![egress.id.clone(), private.into()];
        ics(&egress.id, private)?;
    }
    Ok(())
}

/// Permite que los dispositivos lleguen al DNS, DHCP y proxy de esta app, y nada más.
pub fn firewall(on: bool) -> Res<()> {
    let name = format!("name={NAME}");
    let _ = run("netsh", &["advfirewall", "firewall", "delete", "rule", &name]);
    if !on {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let prog = format!("program={}", exe.display());
    let base = ["advfirewall", "firewall", "add", "rule", &name, "dir=in", "action=allow", &prog];
    run("netsh", &[&base[..], &["remoteip=localsubnet"]].concat())?;
    // El primer mensaje DHCP llega desde 0.0.0.0, que no cuenta como subred local.
    run("netsh", &[&base[..], &["protocol=udp", "localport=67"]].concat())?;
    Ok(())
}

/// Inicio con Windows sin aviso de UAC, mediante una tarea programada.
pub fn autostart(on: bool) -> Res<()> {
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.display().to_string().replace('\'', "''");
        // schtasks no deja quitar los límites de fábrica: no abrir con batería, cerrar al desenchufar y a las 72 h.
        ps(&format!(
            "$u=[Security.Principal.WindowsIdentity]::GetCurrent().Name;\
             $s=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero);\
             Register-ScheduledTask -Force -TaskName {NAME} -Settings $s -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $u) \
             -Action (New-ScheduledTaskAction -Execute '{exe}' -Argument '--minimized') \
             -Principal (New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive -RunLevel Highest) | Out-Null"
        ))
        .map(drop)
    } else {
        if run("schtasks", &["/query", "/tn", NAME]).is_ok() {
            run("schtasks", &["/delete", "/f", "/tn", NAME])?;
        }
        Ok(())
    }
}

/// Cambios del sistema por deshacer. Se guardan en disco para poder revertirlos tras un cierre inesperado.
#[derive(serde::Serialize, serde::Deserialize, Default, Debug)]
// Un archivo de una versión anterior no trae los campos nuevos y aun así debe poder deshacerse.
#[serde(default)]
pub struct Journal {
    pub forwarding: Vec<String>,
    pub metric: Option<(String, Option<u32>)>,
    pub ip: Option<(String, Ipv4Addr)>,
    pub ics: Vec<String>,
    pub power: Option<crate::power::Saved>,
}

impl Journal {
    fn path() -> std::path::PathBuf {
        crate::config::Config::dir().join("restaurar.json")
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(crate::config::Config::dir());
        let _ = std::fs::write(Self::path(), serde_json::to_vec(self).unwrap_or_default());
    }
    pub fn load() -> Option<Journal> {
        serde_json::from_slice(&std::fs::read(Self::path()).ok()?).ok()
    }
    /// Devuelve Windows a su estado previo.
    pub fn undo(&mut self) {
        let list = net::adapters().unwrap_or_default();
        let find = |id: &str| list.iter().find(|a| a.id == id).map(|a| a.index);
        for i in self.forwarding.iter().filter_map(|id| find(id)) {
            let _ = net::set_forwarding(i, false);
        }
        // Con el adaptador desconectado se guarda lo pendiente para cuando vuelva.
        let metric = self.metric.take().filter(|(id, old)| find(id).map(|i| net::set_metric(i, *old)).is_none());
        if let Some((id, ip)) = &self.ip {
            if let Some(i) = find(id) {
                net::remove_ip(i, *ip);
            }
        }
        if let Some(p) = &self.power {
            crate::power::restore(p);
        }
        if !self.ics.is_empty() {
            ics_off(&self.ics.iter().map(String::as_str).collect::<Vec<_>>());
        }
        *self = Journal { metric, ..Default::default() };
        if self.metric.is_some() {
            self.save();
        } else {
            let _ = std::fs::remove_file(Self::path());
        }
    }
    /// Limpia los restos de una ejecución anterior que no terminó bien.
    pub fn recover() {
        if let Some(mut j) = Self::load() {
            let _ = ps(REMOVE);
            let _ = firewall(false);
            j.undo();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lee_restos_de_una_version_anterior() {
        let j: Journal = serde_json::from_str(r#"{"forwarding":["a"],"metric":null,"ip":null,"ics":[]}"#).unwrap();
        assert!(j.forwarding == ["a"] && j.power.is_none());
    }
}
