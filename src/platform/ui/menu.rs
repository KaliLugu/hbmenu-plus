//! Liste des applications (port de `ui/menu.c` et de la partie liste de `menu-list.c`).

use std::sync::Arc;

use super::{App, UiState};
use crate::logic::fileassoc;
use crate::logic::lang::StrId;
use crate::logic::menu::{self as lmenu, EntryType, Listing, MenuEntry, ScanCtx};
use crate::logic::path;
use crate::platform::gfx::{img, load_icon, DrawMode, Gfx, Tex};
use crate::platform::launch::{self, SHOW_REBOOT};
use crate::platform::net;
use crate::platform::sys::{keys, SdmcFs};
use crate::platform::worker::Ctx;
use crate::platform::{FILEASSOC_DIR, ROOT_BASE, START_DIR};

const SCROLLING_SPEED: f32 = 16.0;

pub struct Item {
    pub entry: MenuEntry,
    pub icon: Option<Tex>,
}

#[derive(Default)]
pub struct MenuView {
    pub dirname: String,
    pub items: Vec<Item>,
    pub cur: i32,
    scroll_target: f32,
    scroll_location: f32,
    scroll_velocity: f32,
    previous_touch: (i32, i32),
    first_touch: (i32, i32),
    touch_timer: i32,
    perturbed: bool,
    showing_home_icon: bool,
    home_icon_status: f32,
    stored_buttons: u32,
}

impl MenuView {
    /// Remplace le contenu du menu par un nouveau scan.
    pub fn set_listing(&mut self, gfx: &mut Gfx, listing: Listing) {
        for old in self.items.drain(..) {
            if let Some(t) = old.icon {
                gfx.defer_drop(t);
            }
        }
        self.items = listing
            .entries
            .into_iter()
            .map(|entry| Item {
                icon: load_icon(&entry.icons),
                entry,
            })
            .collect();
        self.dirname = listing.dirname;
        self.cur = 0;
        self.scroll_target = 0.0;
        self.scroll_location = 0.0;
        self.scroll_velocity = 0.0;
        self.touch_timer = 0;
        self.perturbed = false;
    }

    fn n(&self) -> i32 {
        self.items.len() as i32
    }

    fn current(&self) -> Option<&Item> {
        self.items.get(self.cur as usize)
    }
}

fn scan_ctx<'a>(ctx: &'a Ctx, assocs: &'a [MenuEntry]) -> ScanCtx<'a> {
    ScanCtx {
        fs: &SdmcFs,
        lang: ctx.shared.lang,
        can_use_titles: ctx.shared.loader.can_use_titles(),
        root_base: ROOT_BASE,
        start_dir: START_DIR,
        assocs,
    }
}

/// Change de dossier (tâche du worker, port de `changeDirTask`).
pub fn change_dir_job(ctx: &Ctx, dir: String) {
    let assocs = ctx.shared.assocs.read().unwrap().clone();
    let result = lmenu::scan(&scan_ctx(ctx, &assocs), &dir);
    ctx.post(move |app| {
        if let Ok(listing) = result {
            app.menu.set_listing(&mut app.gfx, listing);
        }
        app.ui.enter_state(UiState::Menu);
    });
}

/// Démarrage : associations de fichiers puis `sdmc:/3ds`.
pub fn startup_job(ctx: &Ctx) {
    let assocs = fileassoc::scan(&scan_ctx(ctx, &[]), FILEASSOC_DIR);
    *ctx.shared.assocs.write().unwrap() = Arc::new(assocs);
    change_dir_job(ctx, START_DIR.to_string());
}

impl App {
    fn bubble_h(&self) -> f32 {
        self.gfx.image(img::APPBUBBLE).height
    }

    fn scroll_height(&self) -> f32 {
        (4.0 + self.menu.n() as f32 * (4.0 + self.bubble_h()) - 240.0).max(0.0)
    }

    fn entry_pos(&self, order: i32) -> f32 {
        let mut r = order as f32 * (4.0 + self.bubble_h());
        if order > self.menu.cur {
            r += 4.0;
        }
        r
    }

    fn update_animation(&mut self, max_scroll: f32, val: f32) {
        let bh = self.bubble_h();
        let target = self.entry_pos(self.menu.cur);
        let m = &mut self.menu;
        if m.perturbed {
            m.scroll_target = target - m.scroll_location;
            let border_bot = 240.0 - bh - 4.0;
            if m.scroll_target > border_bot || (max_scroll > 0.0 && m.cur == m.n() - 1) {
                m.scroll_velocity += (m.scroll_target - border_bot) / SCROLLING_SPEED;
            }
            if m.scroll_target < 0.0 || (max_scroll > 0.0 && m.cur == 0) {
                m.scroll_velocity += m.scroll_target / SCROLLING_SPEED;
            }
        } else if max_scroll > 0.0 {
            if m.scroll_location >= max_scroll {
                m.scroll_velocity += (max_scroll - m.scroll_location) / SCROLLING_SPEED;
                if val > 0.0 {
                    m.scroll_velocity -= val;
                }
            } else if m.scroll_location < 0.0 {
                m.scroll_velocity -= m.scroll_location / SCROLLING_SPEED;
                if val < 0.0 {
                    m.scroll_velocity -= val;
                }
            } else {
                m.scroll_velocity -= val;
            }
        }
        m.scroll_location += m.scroll_velocity;
        m.scroll_velocity *= 0.75;
        if m.scroll_velocity.abs() < 1.0 / 1024.0 {
            m.scroll_velocity = 0.0;
            m.perturbed = false;
        }
    }

    fn launch_item(&mut self, idx: usize) {
        let Some(item) = self.menu.items.get(idx) else {
            return;
        };
        let entry = item.entry.clone();
        if entry.kind == EntryType::Folder {
            self.schedule(move |ctx| change_dir_job(ctx, entry.path));
        } else {
            self.schedule(move |ctx| launch::launch_menu_entry(ctx, entry));
        }
    }

    fn toggle_star(&mut self) {
        let old = self.menu.cur as usize;
        let Some(item) = self.menu.items.get_mut(old) else {
            return;
        };
        lmenu::toggle_star(&mut item.entry);

        // Retri en conservant la sélection sur l'entrée basculée
        let mut order: Vec<usize> = (0..self.menu.items.len()).collect();
        order
            .sort_by(|&a, &b| lmenu::compare(&self.menu.items[a].entry, &self.menu.items[b].entry));
        let mut slots: Vec<Option<Item>> = self.menu.items.drain(..).map(Some).collect();
        self.menu.items = order.iter().map(|&i| slots[i].take().unwrap()).collect();
        self.menu.cur = order.iter().position(|&i| i == old).unwrap_or(0) as i32;
        self.menu.perturbed = true;
    }

    pub fn menu_update(&mut self) {
        let inp = self.input;
        let dirs = keys::UP | keys::DOWN | keys::LEFT | keys::RIGHT;
        let down = inp.down | (inp.down_repeat & dirs);
        let held = inp.held;
        let up = inp.up;

        // Évite de compter le SELECT de la combinaison du menu Rosalina
        let mut select_press = false;
        let m = &mut self.menu;
        if down == keys::SELECT && held == keys::SELECT {
            m.stored_buttons = keys::SELECT;
        } else if up & keys::SELECT != 0 {
            if m.stored_buttons == keys::SELECT {
                select_press = true;
            }
        } else {
            m.stored_buttons |= held;
        }

        let settings = self.gfx.image(img::SETTINGS);
        let pressed_settings = down & keys::TOUCH != 0
            && inp.touch.0 as f32 >= 320.0 - settings.width
            && inp.touch.1 as f32 >= 240.0 - settings.height;
        let n = self.menu.n();
        let cur_kind = self.menu.current().map(|i| i.entry.kind);

        if down & keys::A != 0 {
            if n > 0 {
                self.launch_item(self.menu.cur as usize);
            }
        } else if down & keys::B != 0 {
            let dir = path::resolve(&self.menu.dirname, "..");
            self.schedule(move |ctx| change_dir_job(ctx, dir));
        } else if pressed_settings {
            self.settings_open();
        } else if down & keys::START != 0 {
            if self.shared.loader.has_flag(SHOW_REBOOT) {
                self.ui.enter_state(UiState::Reboot);
            } else {
                self.menu.showing_home_icon = true;
            }
        } else if down & keys::Y != 0 {
            self.schedule(net::netloader_task);
        } else if down & keys::X != 0 && n > 0 {
            if cur_kind == Some(EntryType::File) {
                let entry = self.menu.current().unwrap().entry.clone();
                self.schedule(move |ctx| net::netsender_task(ctx, entry));
            }
        } else if select_press && n > 0 {
            if cur_kind == Some(EntryType::File) {
                self.toggle_star();
            }
        } else if n > 0 {
            let mut mv = 0;
            let mut val = inp.cstick.1 as f32 / 64.0;
            if down & keys::UP != 0 {
                mv -= 1;
            }
            if down & keys::DOWN != 0 {
                mv += 1;
            }
            if down & keys::LEFT != 0 {
                mv -= 4;
            }
            if down & keys::RIGHT != 0 {
                mv += 4;
            }
            let old = self.menu.cur;

            if down & keys::TOUCH != 0 {
                self.menu.touch_timer = 0;
                self.menu.first_touch = inp.touch;
            } else if held & keys::TOUCH != 0 {
                val += (inp.touch.1 - self.menu.previous_touch.1) as f32 * 16.0 / 64.0;
                self.menu.touch_timer += self.gfx.frames as i32;
            } else if up & keys::TOUCH != 0 && self.menu.touch_timer < 30 && {
                let (f, p) = (self.menu.first_touch, self.menu.previous_touch);
                (f.0 - p.0).abs() + (f.1 - p.1).abs() < 12
            } {
                // Tapotement : sélectionne, ou lance si déjà sélectionnée
                let location = self.menu.scroll_location + self.menu.previous_touch.1 as f32 - 4.0;
                let mut i = 0;
                let mut sel = None;
                while i < n {
                    if self.entry_pos(i) > location {
                        break;
                    }
                    sel = Some(i);
                    i += 1;
                }
                let sel = sel.unwrap_or(0);
                if self.menu.cur == sel {
                    self.launch_item(sel as usize);
                    return;
                }
                self.menu.cur = sel;
            }

            let new = (self.menu.cur + mv).clamp(0, n - 1);
            self.menu.cur = new;
            if old != new {
                self.menu.perturbed = true;
            }
            self.menu.previous_touch = inp.touch;
            let max = self.scroll_height();
            for _ in 0..self.gfx.frames {
                self.update_animation(max, val);
            }
        }
    }

    pub fn menu_draw_top(&mut self) {
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(g.pal.bar);
        g.quad(0.0, 240.0 - 24.0, 400.0, 24.0);
        g.text_color(g.pal.text);
        g.text_in_box(
            &self.menu.dirname,
            0,
            0.5,
            0.5,
            240.0 - 8.0,
            8.0,
            400.0 - 8.0,
        );
    }

    fn knob_pos(&self, total: f32) -> f32 {
        let total = total - 240.0;
        if total < 0.0 {
            return 5.0;
        }
        let track =
            self.gfx.image(img::SCROLLBARTRACK).height - self.gfx.image(img::SCROLLBARKNOB).height;
        let pos = self.menu.scroll_location.clamp(0.0, total);
        5.0 + pos * track / total
    }

    pub fn menu_draw_bottom(&mut self) {
        self.gfx.set_mode(DrawMode::Drawing);
        self.gfx.set_z(0.4);

        if self.menu.items.is_empty() {
            let (t, m) = (
                self.str(StrId::NoAppsFoundTitle),
                self.str(StrId::NoAppsFoundMsg),
            );
            let g = &mut self.gfx;
            g.with_color(g.pal.panel);
            g.quad(0.0, 60.0, 320.0, 120.0);
            g.text_color(g.pal.text);
            g.text_in_box(t, 0, 0.75, 0.75, 85.0, 8.0, 312.0);
            g.text_draw(8.0, 93.0, 0.5, 0.5, false, m);
        } else {
            let mut y = 0.0;
            let loc = self.menu.scroll_location.floor();
            for (i, item) in self.menu.items.iter().enumerate() {
                y += draw_entry(
                    &mut self.gfx,
                    &item.entry,
                    item.icon.as_ref(),
                    9.0,
                    4.0 + y - loc,
                    i as i32 == self.menu.cur,
                );
            }
            let knob = self.knob_pos(y);
            self.gfx
                .image_draw(img::SCROLLBARTRACK, 0xFFFF_FFFF, 308.0, 5.0);
            self.gfx
                .image_draw(img::SCROLLBARKNOB, 0xFFFF_FFFF, 308.0, knob);
        }

        let s = self.gfx.image(img::SETTINGS);
        self.gfx.image_draw(
            img::SETTINGS,
            0xFFFF_FFFF,
            320.0 - s.width,
            240.0 - s.height,
        );

        if self.menu.showing_home_icon {
            const MAX_OPAC: f32 = 0.75;
            let m = &mut self.menu;
            m.home_icon_status += 1.0 / 32.0;
            let st = m.home_icon_status;
            let opac = if st < 1.0 {
                MAX_OPAC * st.sqrt()
            } else if st < 2.0 {
                MAX_OPAC
            } else if st < 3.0 {
                MAX_OPAC * (3.0 - st).sqrt()
            } else {
                0.0
            };
            if opac > 0.0 {
                let g = &mut self.gfx;
                g.text_color(((opac * 256.0) as u32) << 24);
                if self.system_model == 5 {
                    // New 2DS XL : le bouton HOME est ailleurs
                    g.text_draw(0.0, 200.0, 1.0, 1.0, true, "\n\u{E01A} \u{E073}");
                } else {
                    g.text_in_box("\u{E073}\n▼", 0, 1.0, 1.0, 200.0, 0.0, 320.0);
                }
            } else {
                m.showing_home_icon = false;
                m.home_icon_status = 0.0;
            }
        }
    }
}

/// Dessine une entrée (bulle, icône, textes) ; renvoie sa hauteur.
pub fn draw_entry(
    g: &mut Gfx,
    me: &MenuEntry,
    icon: Option<&Tex>,
    mut x: f32,
    y: f32,
    selected: bool,
) -> f32 {
    let bubble = g.image(img::APPBUBBLE);
    let (bw, bh) = (bubble.width, bubble.height);
    let mut height = bh + 4.0;
    if selected {
        height += 4.0;
        x -= 4.0;
    }
    if y + height <= 0.0 || y >= 240.0 {
        return height;
    }

    let pal = g.pal;
    if selected {
        g.image_draw(img::APPBUBBLE, pal.selection, x, y + 4.0);
    }
    let tint = if me.is_starred {
        pal.entry_starred
    } else {
        pal.entry
    };
    g.image_draw(img::APPBUBBLE, tint, x, y);

    match icon {
        Some(t) => {
            g.with_tex(t.raw(), 0xFFFF_FFFF);
            g.quad(x + 8.0, y + 8.0, 48.0, 48.0);
        }
        None if me.kind == EntryType::Folder => {
            g.image_draw(img::FOLDERICON, 0xFFFF_FFFF, x + 8.0, y + 8.0)
        }
        None => g.image_draw(img::DEFAULTICON, 0xFFFF_FFFF, x + 8.0, y + 8.0),
    }

    if me.is_starred {
        let s = g.image(img::STAR);
        g.image_draw(
            img::STAR,
            0xFFFF_FFFF,
            x - 0.25 * s.width,
            y + bh - 0.75 * s.height,
        );
    }

    g.text_color(g.pal.text);
    g.text_in_box(&me.name, -1, 0.5, 0.5, y + 20.0, x + 66.0, x + bw - 8.0);
    g.text_in_box(
        &me.description,
        -1,
        0.4,
        0.4,
        y + 35.0,
        x + 66.0 + 4.0,
        x + bw - 8.0,
    );
    g.text_in_box(
        &me.author,
        1,
        0.4,
        0.4,
        y + bh - 6.0,
        x + 66.0,
        x + bw - 8.0,
    );
    height
}
