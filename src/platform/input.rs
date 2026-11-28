//! État des boutons, de l'écran tactile et du C-stick pour une trame.

use ctru_sys as sys;

#[derive(Default, Clone, Copy)]
pub struct Input {
    pub down: u32,
    pub down_repeat: u32,
    pub held: u32,
    pub up: u32,
    pub touch: (i32, i32),
    pub cstick: (i32, i32),
}

impl Input {
    /// Port de la lecture d'entrées de `uiUpdate`.
    pub fn scan(irrst: bool) -> Input {
        unsafe {
            sys::hidScanInput();
            let mut t: sys::touchPosition = core::mem::zeroed();
            sys::hidTouchRead(&mut t);
            let mut cs: sys::circlePosition = core::mem::zeroed();
            if irrst {
                sys::irrstScanInput();
                sys::irrstCstickRead(&mut cs);
            }
            let dz = |v: i16| if (v as i32).abs() < 5 { 0 } else { v as i32 };
            Input {
                down: sys::hidKeysDown(),
                down_repeat: sys::hidKeysDownRepeat(),
                held: sys::hidKeysHeld(),
                up: sys::hidKeysUp(),
                touch: (t.px as i32, t.py as i32),
                cstick: (dz(cs.dx), dz(cs.dy)),
            }
        }
    }
}
