//! Sélecteur de titre cible (port de `ui/titleselect.c`), utilisé par le
//! loader *hax 2.x pour les homebrews qui demandent un processus hôte.

use ctru_sys as sys;

use super::menu::draw_entry;
use super::{App, UiState};
use crate::logic::cfmt;
use crate::logic::descriptor::TargetTitle;
use crate::logic::lang::{self, StrId};
use crate::logic::menu::{EntryType, MenuEntry};
use crate::platform::gfx::{img, load_icon, DrawMode, Tex};
use crate::platform::launch;
use crate::platform::sys::keys;
use crate::platform::titles;
use crate::platform::worker::Ctx;

const UPDATE_FREQUENCY_MS: u64 = 250;

#[derive(Default)]
pub struct TitleSelect {
    launch_entry: Option<MenuEntry>,
    icon: Option<(MenuEntry, Option<Tex>)>,
    cur: i32,
    mv: i32,
    cur_tid: u64,
    cur_media: u8,
    last_update: u64,
}

/// Cherche, à partir de `start`, un titre dont le SMDH est lisible.
fn load_title_data(ctx: &Ctx, start: i32, mv: i32) {
    let lang = ctx.shared.lang;
    let titles = ctx.shared.titles.lock().unwrap();
    let count = titles.count() as i32;
    let mut cur = start;
    let mut last = (0u64, 0u8);
    if count > 0 {
        loop {
            if let Some((tid, media)) = titles.get(cur as usize) {
                last = (tid, media);
                if let Some(smdh) = titles::load_smdh(tid, media) {
                    drop(titles);
                    ctx.post(move |app| {
                        let mut e = MenuEntry::new(EntryType::File, "");
                        e.apply_smdh(&smdh, lang);
                        let tex = load_icon(&e.icons);
                        if let Some((_, Some(old))) = app.title_select.icon.replace((e, tex)) {
                            app.gfx.defer_drop(old);
                        }
                        let ts = &mut app.title_select;
                        ts.cur = cur;
                        ts.cur_tid = tid;
                        ts.cur_media = media;
                        app.ui.enter_state(UiState::TitleSelect);
                    });
                    return;
                }
            }
            cur = (cur + mv).rem_euclid(count);
            if cur == start || mv == 0 {
                break;
            }
        }
    }
    drop(titles);
    let (tid, media) = last;
    ctx.post(move |app| {
        app.title_select.cur = -1;
        app.ui.exit_state();
        let msg = cfmt::format(
            lang::get(lang, StrId::ErrorReadingTitleMetadata),
            &[
                ((tid >> 32) as u32).into(),
                (tid as u32).into(),
                media.into(),
            ],
        );
        app.error_screen(lang::get(lang, StrId::TitleSelector).to_string(), msg);
    });
}

impl App {
    /// Ouvre le sélecteur pour `me` (port de `titleSelectInit`).
    pub fn title_select_init(&mut self, me: MenuEntry) {
        let count = {
            let mut t = self.shared.titles.lock().unwrap();
            t.check_update();
            t.count()
        };
        self.title_select.last_update = unsafe { sys::osGetTime() };
        if count == 0 {
            self.error_screen(
                self.str(StrId::TitleSelector).to_string(),
                self.str(StrId::NoTitlesFound).to_string(),
            );
            return;
        }
        self.title_select.cur = -1;
        self.title_select.launch_entry = Some(me);
        self.ui.enter_state(UiState::TitleSelect);
    }

    pub fn title_select_update(&mut self) {
        let down = self.input.down;
        let ts = &mut self.title_select;

        if ts.cur < 0 {
            ts.cur = 0;
            ts.mv = 1;
            self.schedule(|ctx| load_title_data(ctx, 0, 1));
            return;
        }

        let now = unsafe { sys::osGetTime() };
        if now.saturating_sub(ts.last_update) > UPDATE_FREQUENCY_MS {
            ts.last_update = now;
            if self.shared.titles.lock().unwrap().refresh_counts() {
                self.title_select.cur = -1;
                self.schedule(|ctx| {
                    ctx.shared.titles.lock().unwrap().update();
                    ctx.post(|app| app.ui.enter_state(UiState::TitleSelect));
                });
                return;
            }
        }

        if down & (keys::A | keys::B) != 0 {
            if let Some((_, Some(t))) = self.title_select.icon.take() {
                self.gfx.defer_drop(t);
            }
            self.ui.exit_state();
            if down & keys::A != 0 {
                if let Some(mut e) = self.title_select.launch_entry.take() {
                    let ts = &self.title_select;
                    e.selected_title = Some(TargetTitle {
                        tid: ts.cur_tid,
                        mediatype: ts.cur_media,
                    });
                    self.schedule(move |ctx| launch::launch_menu_entry(ctx, e));
                }
            }
            return;
        }

        let mut mv = 0;
        if down & keys::RIGHT != 0 {
            mv += 1;
        }
        if down & keys::LEFT != 0 {
            mv -= 1;
        }
        let count = self.shared.titles.lock().unwrap().count() as i32;
        if count == 0 {
            return;
        }
        let ts = &mut self.title_select;
        ts.mv = mv;
        let tgt = (ts.cur + mv).rem_euclid(count);
        if tgt != ts.cur {
            ts.cur = tgt;
            self.schedule(move |ctx| load_title_data(ctx, tgt, mv));
        }
    }

    pub fn title_select_draw_bottom(&mut self) {
        let (title, msg) = (self.str(StrId::TitleSelector), self.str(StrId::SelectTitle));
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(0x80FF_FFFF);
        g.quad(0.0, 10.0, 320.0, 120.0);
        g.text_color(0xFF54_5454);
        g.text_in_box(title, 0, 0.75, 0.75, 35.0, 8.0, 312.0);
        g.text_draw(8.0, 43.0, 0.5, 0.5, false, msg);

        if let Some((e, tex)) = &self.title_select.icon {
            let x = (320.0 - self.gfx.image(img::APPBUBBLE).width) / 2.0 + 4.0;
            draw_entry(&mut self.gfx, e, tex.as_ref(), x, 150.0 - 4.0, true);
        }
    }
}
