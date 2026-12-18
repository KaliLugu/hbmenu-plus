//! Shared `soc:U` service.
//!
//! libctru opens it only once per process, but curl (store, updater) and the
//! netloader/netsender can need it at the same time: users share one session,
//! closed when the last one is dropped.

use std::alloc::{alloc, dealloc, Layout};
use std::sync::Mutex;

use ctru_sys as sys;

use super::sys::failed;

/// Buffer handed to the service (must be 0x1000-aligned, kept until `socExit`).
const SIZE: usize = 0x10_0000;
const ALIGN: usize = 0x1000;

struct State {
    users: usize,
    buf: usize,
}

static STATE: Mutex<State> = Mutex::new(State { users: 0, buf: 0 });

fn layout() -> Layout {
    Layout::from_size_align(SIZE, ALIGN).unwrap()
}

/// Keeps `soc:U` open while alive.
pub struct Soc(());

impl Soc {
    pub fn acquire() -> Option<Soc> {
        let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if st.users == 0 {
            let buf = unsafe { alloc(layout()) };
            if buf.is_null() {
                return None;
            }
            if failed(unsafe { sys::socInit(buf.cast(), SIZE as u32) }) {
                unsafe { dealloc(buf, layout()) };
                return None;
            }
            st.buf = buf as usize;
        }
        st.users += 1;
        Some(Soc(()))
    }
}

impl Drop for Soc {
    fn drop(&mut self) {
        let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
        st.users -= 1;
        if st.users == 0 {
            unsafe {
                let _ = sys::socExit();
                dealloc(st.buf as *mut u8, layout());
            }
            st.buf = 0;
        }
    }
}
