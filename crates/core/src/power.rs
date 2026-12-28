//! Ahorro de energía del Wi-Fi en el plan activo de Windows. Con batería suele venir en «medio» y provoca cortes.
use crate::Res;
use serde::{Deserialize, Serialize};
use windows::{
    core::GUID,
    Win32::{
        Foundation::{LocalFree, HLOCAL},
        System::Power::*,
    },
};

const GROUP: GUID = GUID::from_u128(0x19cbb8fa_5279_450e_9fac_8a3d5fedd0c1);
const SETTING: GUID = GUID::from_u128(0x12bbebe6_58d6_4636_95bb_3217ef867c1a);

/// Valores previos, enchufada y con batería; 0 es rendimiento máximo.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Saved {
    pub scheme: u128,
    pub ac: u32,
    pub dc: u32,
}

fn active() -> Res<GUID> {
    unsafe {
        let mut p = std::ptr::null_mut();
        PowerGetActiveScheme(None, &mut p).ok().map_err(|e| e.message())?;
        let g = *p;
        LocalFree(Some(HLOCAL(p as _)));
        Ok(g)
    }
}

fn read(scheme: &GUID) -> Res<(u32, u32)> {
    let (mut ac, mut dc) = (0, 0);
    unsafe {
        PowerReadACValueIndex(None, Some(scheme), Some(&GROUP), Some(&SETTING), &mut ac).ok().map_err(|e| e.message())?;
        if PowerReadDCValueIndex(None, Some(scheme), Some(&GROUP), Some(&SETTING), &mut dc) != 0 {
            return Err("No se pudo leer el ahorro de energía del Wi-Fi.".into());
        }
    }
    Ok((ac, dc))
}

fn write(scheme: &GUID, ac: u32, dc: u32) -> Res<()> {
    unsafe {
        PowerWriteACValueIndex(None, scheme, Some(&GROUP), Some(&SETTING), ac).ok().map_err(|e| e.message())?;
        if PowerWriteDCValueIndex(None, scheme, Some(&GROUP), Some(&SETTING), dc) != 0 {
            return Err("No se pudo cambiar el ahorro de energía del Wi-Fi.".into());
        }
        // Los valores solo rigen al volver a activar el plan. Si el usuario eligió otro, no se le cambia.
        if active()? == *scheme {
            PowerSetActiveScheme(None, Some(scheme)).ok().map_err(|e| e.message())?;
        }
    }
    Ok(())
}

/// Lo que habría que recordar antes de quitar el ahorro, o `None` si ya está quitado.
pub fn current() -> Res<Option<Saved>> {
    let s = active()?;
    let (ac, dc) = read(&s)?;
    Ok((ac != 0 || dc != 0).then_some(Saved { scheme: s.to_u128(), ac, dc }))
}

pub fn full(s: &Saved) -> Res<()> {
    write(&GUID::from_u128(s.scheme), 0, 0)
}

/// Repone los valores previos, salvo que alguien los haya cambiado mientras tanto.
pub fn restore(s: &Saved) {
    let g = GUID::from_u128(s.scheme);
    if read(&g) == Ok((0, 0)) {
        let _ = write(&g, s.ac, s.dc);
    }
}

/// Evita que la PC se suspenda. Windows lo asocia al hilo que lo pide: hay que llamarla siempre desde el mismo.
pub fn keep_awake(on: bool) {
    unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lee_el_plan_activo() {
        assert!(read(&active().unwrap()).is_ok());
    }
}
