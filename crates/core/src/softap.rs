//! Punto de acceso con Wi-Fi Direct en modo heredado. Funciona donde ya no existe la "red hospedada".
use crate::{lock, Res};
use std::{
    collections::{HashMap, HashSet},
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
use windows::{
    core::{Ref, HSTRING},
    Devices::WiFiDirect::*,
    Foundation::TypedEventHandler,
    Security::Credentials::PasswordCredential,
};

pub struct SoftAp {
    publisher: WiFiDirectAdvertisementPublisher,
    _listener: WiFiDirectConnectionListener,
    // Windows desconecta al cliente si se suelta su objeto.
    devices: Arc<Mutex<Vec<WiFiDirectDevice>>>,
    /// Direcciones físicas que Windows ha identificado alguna vez.
    known: Mutex<HashSet<String>>,
}

/// Direcciones físicas dentro del identificador de un dispositivo.
fn macs(id: &str) -> Vec<String> {
    id.split(|c: char| !c.is_ascii_hexdigit() && c != ':' && c != '-')
        .filter(|w| w.len() == 17 && w.split([':', '-']).count() == 6 && w.split([':', '-']).all(|h| h.len() == 2))
        .map(|w| w.to_ascii_uppercase().replace('-', ":"))
        .collect()
}

fn explain(e: WiFiDirectError) -> String {
    match e {
        WiFiDirectError::RadioNotAvailable => "El Wi-Fi está apagado o en modo avión. Enciéndelo e inténtalo otra vez.".into(),
        WiFiDirectError::ResourceInUse => {
            "La tarjeta Wi-Fi está ocupada. Detén cualquier otro hotspot, como el de Connectify o la zona con cobertura inalámbrica de Windows.".into()
        }
        _ => "Windows detuvo el punto de acceso. Revisa que la tarjeta Wi-Fi admita Wi-Fi Direct.".into(),
    }
}

impl SoftAp {
    /// Wi-Fi Direct no deja elegir la banda.
    pub fn start(ssid: &str, pass: &str, _band: &str) -> Res<SoftAp> {
        let (tx, rx) = mpsc::channel();
        let ap = Self::build(ssid, pass, tx).map_err(|e| format!("Wi-Fi Direct: {}", e.message()))?;
        match rx.recv_timeout(Duration::from_secs(12)) {
            Ok(Ok(())) => Ok(ap),
            Ok(Err(e)) => Err(explain(e)),
            Err(_) => Err("La tarjeta Wi-Fi no respondió a tiempo.".into()),
        }
    }

    fn build(ssid: &str, pass: &str, tx: mpsc::Sender<Result<(), WiFiDirectError>>) -> windows::core::Result<SoftAp> {
        let publisher = WiFiDirectAdvertisementPublisher::new()?;
        let adv = publisher.Advertisement()?;
        adv.SetIsAutonomousGroupOwnerEnabled(true)?;
        let legacy = adv.LegacySettings()?;
        legacy.SetIsEnabled(true)?;
        legacy.SetSsid(&HSTRING::from(ssid))?;
        let cred = PasswordCredential::new()?;
        cred.SetPassword(&HSTRING::from(pass))?;
        legacy.SetPassphrase(&cred)?;
        publisher.StatusChanged(&TypedEventHandler::new(
            move |_, e: Ref<WiFiDirectAdvertisementPublisherStatusChangedEventArgs>| {
                let e = e.ok()?;
                match e.Status()? {
                    WiFiDirectAdvertisementPublisherStatus::Started => drop(tx.send(Ok(()))),
                    WiFiDirectAdvertisementPublisherStatus::Aborted => drop(tx.send(Err(e.Error()?))),
                    _ => {}
                }
                Ok(())
            },
        ))?;

        let devices: Arc<Mutex<Vec<WiFiDirectDevice>>> = Default::default();
        let listener = WiFiDirectConnectionListener::new()?;
        let store = devices.clone();
        listener.ConnectionRequested(&TypedEventHandler::new(
            move |_, e: Ref<WiFiDirectConnectionRequestedEventArgs>| {
                let id = e.ok()?.GetConnectionRequest()?.DeviceInformation()?.Id()?;
                let store = store.clone();
                std::thread::spawn(move || {
                    if let Ok(d) = WiFiDirectDevice::FromIdAsync(&id).and_then(|op| op.get()) {
                        let mut s = lock(&store);
                        s.retain(|x| x.ConnectionStatus() == Ok(WiFiDirectConnectionStatus::Connected));
                        s.push(d);
                    }
                });
                Ok(())
            },
        ))?;
        publisher.Start()?;
        Ok(SoftAp { publisher, _listener: listener, devices, known: Default::default() })
    }

    /// Por dirección física, si cada dispositivo sigue asociado al Wi-Fi. Los que Windows no identifica no aparecen.
    pub fn stations(&self) -> HashMap<String, bool> {
        let on: Vec<String> = lock(&self.devices)
            .iter()
            .filter(|d| d.ConnectionStatus() == Ok(WiFiDirectConnectionStatus::Connected))
            .filter_map(|d| d.DeviceId().ok())
            .flat_map(|i| macs(&i.to_string()))
            .collect();
        let mut known = lock(&self.known);
        known.extend(on.iter().cloned());
        known.iter().map(|m| (m.clone(), on.contains(m))).collect()
    }

    pub fn running(&self) -> bool {
        self.publisher.Status() == Ok(WiFiDirectAdvertisementPublisherStatus::Started)
    }
}

impl Drop for SoftAp {
    fn drop(&mut self) {
        for d in lock(&self.devices).drain(..) {
            let _ = d.Close();
        }
        let _ = self.publisher.Stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direccion_en_el_identificador() {
        assert_eq!(macs("WiFiDirect#02:00:00:42:76:97"), ["02:00:00:42:76:97"]);
        assert_eq!(macs(r"\\?\SWD#WiFiDirect#02-00-00-42-76-97#{439b20af-8955-405b-99f0-a62af0c68d43}"), ["02:00:00:42:76:97"]);
        assert!(macs("{439b20af-8955-405b-99f0-a62af0c68d43}").is_empty());
    }
}
