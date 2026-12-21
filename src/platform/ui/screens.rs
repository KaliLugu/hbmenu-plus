//! Écrans simples : erreur, redémarrage, netloader, netsender
//! (port de `ui/error.c`, `ui/reboot.c`, et des parties UI du réseau).

use std::sync::atomic::Ordering::SeqCst;

use ctru_sys as sys;

use super::App;
use crate::logic::cfmt;
use crate::logic::lang::{self, StrId};
use crate::logic::netproto::PORT;
use crate::platform::gfx::DrawMode;
use crate::platform::launch;
use crate::platform::net::{self, NetState};
use crate::platform::sys::{keys, succeeded};

impl App {
    fn panel(&mut self, y: f32) {
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(g.pal.panel);
        g.quad(0.0, y, 320.0, 120.0);
        g.text_color(g.pal.text);
    }

    // --- Erreur ---

    pub fn error_update(&mut self) {
        if self.input.down & keys::B != 0 {
            self.ui.exit_state();
        }
    }

    pub fn error_draw_bottom(&mut self) {
        self.panel(60.0);
        let (title, msg) = (&self.error.0, &self.error.1);
        self.gfx.text_in_box(title, 0, 0.75, 0.75, 85.0, 8.0, 312.0);
        self.gfx.text_draw(8.0, 93.0, 0.5, 0.5, false, msg);
    }

    // --- Redémarrage (loader *hax 2.x) ---

    pub fn reboot_update(&mut self) {
        if self.rebooting {
            return;
        }
        let down = self.input.down;
        if down & (keys::A | keys::X) != 0 {
            self.rebooting = true;
            self.gfx.set_fade(-1.0 / 60.0);
            if down & keys::X == 0 && launch::launch_home_menu(self.hb_kill) {
                self.ui.exit_loop();
            } else {
                unsafe {
                    let _ = sys::APT_HardwareResetAsync();
                }
            }
            return;
        }
        if down & keys::Y != 0 && launch::gamecard_present() && succeeded(unsafe { sys::nsInit() })
        {
            // Redémarre sur la cartouche
            self.rebooting = true;
            self.gfx.set_fade(-1.0 / 60.0);
            unsafe {
                let _ = sys::NS_RebootToTitle(2, 0, 0);
                sys::nsExit();
            }
            return;
        }
        if down & keys::B != 0 {
            self.ui.exit_state();
        }
    }

    pub fn reboot_draw_bottom(&mut self) {
        self.panel(60.0);
        let id = if self.hb_kill != 0 {
            StrId::ReturnToHome
        } else {
            StrId::Reboot
        };
        let s = self.str(id);
        self.gfx.text_draw(8.0, 68.0, 0.6, 0.6, false, s);
    }

    // --- Réseau ---

    fn network_draw_bottom(&mut self, title: StrId, other: Option<String>, st: &NetState) {
        self.panel(60.0);
        let title = self.str(title);
        self.gfx.text_in_box(title, 0, 0.75, 0.75, 85.0, 8.0, 312.0);

        let filelen = st.filelen.load(SeqCst);
        let filetotal = st.filetotal.load(SeqCst);
        let transferring = st.connected.load(SeqCst) && filelen > 0;
        let text = other.unwrap_or_else(|| {
            if st.host_ip.load(SeqCst) == 0 {
                self.str(StrId::NetworkOffline).to_string()
            } else {
                cfmt::format(
                    self.str(StrId::NetworkTransferring),
                    &[(filetotal / 1024).into(), (filelen / 1024).into()],
                )
            }
        });
        self.gfx.text_draw(8.0, 93.0, 0.5, 0.5, false, &text);

        if transferring {
            let progress = filetotal as f32 / filelen as f32;
            let width = progress * 320.0;
            let g = &mut self.gfx;
            g.with_color(0xC000_E000);
            g.quad(0.0, 164.0, width, 16.0);
            g.with_color(0xC0C0_C0C0);
            g.quad(width, 164.0, 320.0 - width, 16.0);
            g.text_color(0xFF00_0000);
            g.text_in_box(
                &format!("{:.2}%", progress * 100.0),
                0,
                0.5,
                0.5,
                177.0,
                0.0,
                320.0,
            );
        }
    }

    pub fn netloader_update(&mut self) {
        let st = &self.shared.netloader;
        if st.want_exit.load(SeqCst) || st.connected.load(SeqCst) {
            return;
        }
        if self.input.down & keys::B != 0 {
            st.cancel();
        }
    }

    pub fn netloader_draw_bottom(&mut self) {
        let shared = self.shared.clone();
        let st = &shared.netloader;
        let other = (!st.connected.load(SeqCst)).then(|| {
            let ip = st.host_ip.load(SeqCst);
            cfmt::format(
                lang::get(self.lang, StrId::NetLoaderActive),
                &[
                    (ip & 0xFF).into(),
                    ((ip >> 8) & 0xFF).into(),
                    ((ip >> 16) & 0xFF).into(),
                    (ip >> 24).into(),
                    (PORT as u32).into(),
                ],
            )
        });
        self.network_draw_bottom(StrId::NetLoader, other, st);
    }

    pub fn netsender_update(&mut self) {
        let shared = self.shared.clone();
        let st = &shared.netsender;
        if st.want_exit.load(SeqCst) || st.connected.load(SeqCst) {
            return;
        }
        if self.input.down & keys::B != 0 {
            st.cancel();
            return;
        }
        if st.done_searching.load(SeqCst) && st.prompt_ip.swap(false, SeqCst) {
            let ip = net::ask_ip(self.lang);
            if ip.is_none() {
                st.want_exit.store(true, SeqCst);
            }
            if let Some(tx) = st.ip_reply.lock().unwrap().take() {
                let _ = tx.send(ip);
            }
        }
    }

    pub fn netsender_draw_bottom(&mut self) {
        let shared = self.shared.clone();
        let st = &shared.netsender;
        let other =
            (!st.done_searching.load(SeqCst)).then(|| self.str(StrId::NetSenderActive).to_string());
        self.network_draw_bottom(StrId::NetSender, other, st);
    }
}
