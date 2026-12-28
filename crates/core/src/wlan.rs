//! Datos de la red Wi-Fi a la que está conectada la PC.
use crate::Res;
use windows::{
    core::{HSTRING, PWSTR},
    Win32::{Foundation::HANDLE, NetworkManagement::WiFi::*},
};

struct Client(HANDLE);
impl Client {
    fn open() -> Res<Self> {
        let (mut v, mut h) = (0, HANDLE::default());
        match unsafe { WlanOpenHandle(2, None, &mut v, &mut h) } {
            0 => Ok(Client(h)),
            e => Err(format!("El servicio Wi-Fi no responde ({e}).")),
        }
    }
    /// Interfaz conectada, si la hay.
    fn connected(&self) -> Option<windows::core::GUID> {
        unsafe {
            let mut l = std::ptr::null_mut();
            if WlanEnumInterfaces(self.0, None, &mut l) != 0 {
                return None;
            }
            let s = std::slice::from_raw_parts((*l).InterfaceInfo.as_ptr(), (*l).dwNumberOfItems as usize);
            let g = s.iter().find(|i| i.isState == wlan_interface_state_connected).map(|i| i.InterfaceGuid);
            WlanFreeMemory(l as _);
            g
        }
    }
    fn query<T: Copy>(&self, g: &windows::core::GUID, op: WLAN_INTF_OPCODE) -> Res<T> {
        unsafe {
            let (mut n, mut p) = (0u32, std::ptr::null_mut());
            let e = WlanQueryInterface(self.0, g, op, None, &mut n, &mut p, None);
            if e != 0 || (n as usize) < std::mem::size_of::<T>() {
                return Err(if e == 5 {
                    "Windows bloquea los datos del Wi-Fi. Activa Configuración > Privacidad > Ubicación.".into()
                } else {
                    format!("No se pudo leer la red Wi-Fi ({e}).")
                });
            }
            let v = std::ptr::read_unaligned(p as *const T);
            WlanFreeMemory(p);
            Ok(v)
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

/// Canal actual de la PC. El hotspot normalmente comparte la misma banda.
pub fn channel() -> Option<u32> {
    let c = Client::open().ok()?;
    c.query(&c.connected()?, wlan_intf_opcode_channel_number).ok()
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let a = xml.find(&format!("<{name}>"))? + name.len() + 2;
    Some(&xml[a..a + xml[a..].find(&format!("</{name}>"))?])
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Nombre y clave de la red actual, para el modo repetidor. La clave requiere administrador.
pub fn current_credentials() -> Res<(String, String)> {
    let c = Client::open()?;
    let g = c.connected().ok_or("Conecta la PC a la red Wi-Fi que quieres repetir.")?;
    let a: WLAN_CONNECTION_ATTRIBUTES = c.query(&g, wlan_intf_opcode_current_connection)?;
    let end = a.strProfileName.iter().position(|&x| x == 0).unwrap_or(a.strProfileName.len());
    let profile = HSTRING::from_wide(&a.strProfileName[..end]);
    let mut xml = PWSTR::null();
    let mut flags = WLAN_PROFILE_GET_PLAINTEXT_KEY;
    let text = unsafe {
        let e = WlanGetProfile(c.0, &g, &profile, None, &mut xml, Some(&mut flags), None);
        if e != 0 {
            return Err(format!("No se pudo leer el perfil de la red Wi-Fi ({e})."));
        }
        let t = xml.to_string().unwrap_or_default();
        WlanFreeMemory(xml.0 as _);
        t
    };
    parse_profile(&text)
}

fn parse_profile(xml: &str) -> Res<(String, String)> {
    let ssid = tag(xml, "SSID").and_then(|s| tag(s, "name")).map(unescape).ok_or("El perfil Wi-Fi no tiene nombre.")?;
    if tag(xml, "protected") == Some("true") {
        return Err("Windows no entregó la clave de la red. Abre la app como administrador.".into());
    }
    let key = tag(xml, "keyMaterial")
        .map(unescape)
        .ok_or("Esta red no usa contraseña (abierta o empresarial). Usa el modo Hotspot en su lugar.")?;
    Ok((ssid, key))
}

#[cfg(test)]
mod tests {
    #[test]
    fn lee_perfil() {
        let x = "<WLANProfile><name>p</name><SSIDConfig><SSID><hex>00</hex><name>Casa &amp; Co</name></SSID></SSIDConfig><protected>false</protected><keyMaterial>abc12345</keyMaterial></WLANProfile>";
        assert_eq!(super::parse_profile(x).unwrap(), ("Casa & Co".into(), "abc12345".into()));
        assert!(super::parse_profile(&x.replace("false", "true")).is_err());
    }
}
