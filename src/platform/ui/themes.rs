//! Themes section of the settings: installed themes and theme store.

use std::collections::HashMap;

use super::settings::row_at;
use super::{App, UiState};
use crate::logic::grid::{Grid, GridInput, CELL_H, CELL_W};
use crate::logic::lang::Ext;
use crate::logic::store::{self, Status, StoreTheme};
use crate::logic::theme::{self, Theme};
use crate::logic::thumb;
use crate::platform::gfx::{DrawMode, Gfx, Sprite};
use crate::platform::store::{Browse, Catalog, ThumbKey, Tiles};
use crate::platform::sys::keys;
use crate::platform::SETTINGS_PATH;

const ROWS: usize = 2;
const THUMB_W: f32 = 80.0;
const THUMB_H: f32 = 96.0;
/// Thumbnails kept in memory (64 KB each).
const MAX_THUMBS: usize = 36;
/// Longest name under a thumbnail; the top screen shows it in full.
const NAME_CHARS: usize = 16;

const WHITE: u32 = 0xFFFF_FFFF;
const BADGE: u32 = 0xC000_0000;
const PROGRESS: u32 = 0xFF50_B040;

#[derive(Default)]
pub struct ThemesView {
    row: usize,
    picker: Grid,
    store: Grid,
    confirm_delete: bool,
    /// `None`: could not be loaded, do not ask again.
    thumbs: HashMap<ThumbKey, Option<Sprite>>,
    /// Only one request at a time, so what is on screen always comes first.
    pending: Option<ThumbKey>,
    /// The theme changed since the request: ignore its answer.
    stale: bool,
}

struct Cell {
    key: ThumbKey,
    name: String,
    badge: Option<String>,
    /// Percentage of the download in progress.
    progress: Option<u32>,
}

fn shorten(name: &str) -> String {
    if name.chars().count() <= NAME_CHARS {
        return name.to_string();
    }
    name.chars().take(NAME_CHARS - 1).chain(['…']).collect()
}

impl App {
    pub fn themes_open(&mut self) {
        self.themes_view.row = 0;
        let effects = self.worker.effect_sender();
        self.store.start(&self.shared, &effects);
        self.ui.enter_state(UiState::Themes);
    }

    fn save_settings(&self) {
        let _ = self.settings.save(SETTINGS_PATH);
    }

    /// Applies an installed theme and remembers it.
    fn use_theme(&mut self, id: &str) {
        let same = |t: &Theme| t.id.eq_ignore_ascii_case(id);
        if let Some(i) = self.themes.iter().position(same) {
            self.apply_theme(i);
            self.save_settings();
        }
    }

    /// The list of themes changed: find the active one again.
    fn refresh_theme_idx(&mut self) {
        let id = &self.theme.theme.id;
        let idx = self.themes.iter().position(|t| t.id == *id);
        self.settings_view.theme_idx = idx.unwrap_or(0);
    }

    /// Called every frame, whatever the screen: the queue keeps going.
    pub fn store_pump(&mut self) {
        self.store.start_next_download();
    }

    /// A download has just been installed.
    pub fn theme_installed(&mut self, t: Theme) {
        let selected = self.themes.get(self.themes_view.picker.sel);
        let selected = selected.map(|t| t.id.clone());
        let id = t.id.clone();
        theme::upsert(&mut self.themes, t);
        if let Some(i) = selected.and_then(|s| self.themes.iter().position(|t| t.id == s)) {
            self.themes_view.picker.sel = i;
        }
        self.drop_thumb(&ThumbKey::Installed(id.clone()));
        if self.theme.theme.id == id {
            // Updated while in use.
            self.use_theme(&id);
        } else {
            self.refresh_theme_idx();
        }
    }

    // --- Thumbnails ---

    fn drop_thumb(&mut self, key: &ThumbKey) {
        if let Some(Some(s)) = self.themes_view.thumbs.remove(key) {
            self.gfx.defer_drop(s.into_tex());
        }
        if self.themes_view.pending.as_ref() == Some(key) {
            self.themes_view.stale = true;
        }
    }

    pub(super) fn drop_thumbs(&mut self) {
        for s in self.themes_view.thumbs.drain().filter_map(|(_, s)| s) {
            self.gfx.defer_drop(s.into_tex());
        }
        self.themes_view.pending = None;
        self.themes_view.stale = false;
    }

    pub fn thumb_ready(&mut self, key: ThumbKey, tiles: Option<Tiles>) {
        if self.themes_view.pending.as_ref() != Some(&key) {
            return;
        }
        self.themes_view.pending = None;
        if std::mem::take(&mut self.themes_view.stale) {
            return;
        }
        let sprite = tiles.and_then(|t| {
            let side = (thumb::TEX, thumb::TEX);
            Sprite::from_tiles((thumb::WIDTH, thumb::HEIGHT), side, &t)
        });
        self.themes_view.thumbs.insert(key, sprite);
    }

    /// Asks for the first missing thumbnail among those on screen.
    fn request_thumb(&mut self, visible: Vec<(ThumbKey, Browse)>) {
        if self.themes_view.pending.is_some() {
            return;
        }
        if self.themes_view.thumbs.len() > MAX_THUMBS {
            let all = self.themes_view.thumbs.keys();
            let hidden: Vec<_> = all
                .filter(|k| !visible.iter().any(|(v, _)| v == *k))
                .cloned()
                .collect();
            hidden.iter().for_each(|k| self.drop_thumb(k));
        }
        let thumbs = &self.themes_view.thumbs;
        let missing = visible.into_iter().find(|(k, _)| !thumbs.contains_key(k));
        if let Some((key, job)) = missing {
            if self.store.browse(job) {
                self.themes_view.pending = Some(key);
            }
        }
    }

    // --- Shared by both grids ---

    fn grid_input(&self) -> GridInput {
        let inp = self.input;
        let down = inp.down | inp.down_repeat;
        let axis = |neg: u32, pos: u32| (down & pos != 0) as i32 - (down & neg != 0) as i32;
        GridInput {
            dx: axis(keys::LEFT, keys::RIGHT),
            dy: axis(keys::UP, keys::DOWN),
            touch_down: inp.down & keys::TOUCH != 0,
            touch: (inp.held & keys::TOUCH != 0).then_some(inp.touch),
            stick: -inp.cstick.1 as f32 / 16.0,
            frames: self.gfx.frames,
        }
    }

    fn draw_backdrop(&mut self) {
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(g.pal.panel);
        g.quad(0.0, 0.0, 320.0, 240.0);
    }

    fn draw_grid(&mut self, grid: (usize, f32), cells: &[((f32, f32), bool, Cell)]) {
        self.draw_backdrop();
        let (n, scroll) = grid;
        let g = &mut self.gfx;
        for ((x, y), selected, cell) in cells {
            if *selected {
                g.with_color(g.pal.selection);
                g.quad(x + 2.0, y + 1.0, CELL_W - 4.0, CELL_H - 2.0);
            }
            let (tx, ty) = (x + (CELL_W - THUMB_W) / 2.0, y + 4.0);
            match self.themes_view.thumbs.get(&cell.key) {
                Some(Some(s)) => g.sprite_draw(s, WHITE, tx, ty, THUMB_W, THUMB_H),
                _ => {
                    g.with_color(g.pal.bar);
                    g.quad(tx, ty, THUMB_W, THUMB_H);
                }
            }
            draw_badge(g, cell, tx, ty + THUMB_H - 14.0);
            g.text_color(g.pal.text);
            let (left, right) = (x + 4.0, x + CELL_W - 4.0);
            g.text_in_box(&cell.name, 0, 0.45, 0.45, y + CELL_H - 5.0, left, right);
        }

        let max = Grid::max_scroll(n);
        if max > 0.0 {
            let h = 232.0 * 240.0 / (240.0 + max);
            g.with_color(g.pal.bar);
            g.quad(310.0, 4.0, 5.0, 232.0);
            g.with_color(g.pal.text);
            g.quad(310.0, 4.0 + (232.0 - h) * scroll / max, 5.0, h);
        }
    }

    /// Four centered lines at the bottom of the top screen.
    fn draw_details(&mut self, name: &str, info: &str, description: &str, help: &str) {
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(g.pal.panel);
        g.quad(0.0, 138.0, 400.0, 102.0);
        g.text_color(g.pal.text);
        g.text_in_box(name, 0, 0.75, 0.75, 162.0, 8.0, 392.0);
        g.text_in_box(info, 0, 0.5, 0.5, 181.0, 8.0, 392.0);
        g.text_in_box(description, 0, 0.45, 0.45, 202.0, 8.0, 392.0);
        g.text_in_box(help, 0, 0.5, 0.5, 230.0, 8.0, 392.0);
    }

    /// Current download, on a band of the top screen.
    fn draw_queue(&mut self) {
        let Some(t) = self.store.queue.active() else {
            return;
        };
        let mut text = self.ext(Ext::Downloading).replace("%s", &t.name);
        if let Some(Status::Downloading(p)) = self.store.queue.status(&t.id) {
            text += &format!("  {p} %");
        }
        let waiting = self.store.queue.waiting();
        if waiting > 0 {
            text += &format!("  (+{waiting})");
        }
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(g.pal.bar);
        g.quad(0.0, 22.0, 400.0, 22.0);
        g.text_color(g.pal.text);
        g.text_in_box(&text, 0, 0.5, 0.5, 38.0, 8.0, 392.0);
    }

    // --- Section menu ---

    pub fn themes_update(&mut self) {
        let inp = self.input;
        let down = inp.down | (inp.down_repeat & (keys::UP | keys::DOWN));
        if down & keys::B != 0 {
            self.ui.exit_state();
            return;
        }
        if down & (keys::UP | keys::DOWN) != 0 {
            self.themes_view.row = (self.themes_view.row + 1) % ROWS;
        }
        let mut open = down & keys::A != 0;
        if down & keys::TOUCH != 0 {
            if let Some(r) = row_at(inp.touch.0 as f32, inp.touch.1 as f32, ROWS) {
                self.themes_view.row = r;
                open = true;
            }
        }
        if !open {
            return;
        }
        if self.themes_view.row == 0 {
            let idx = self.settings_view.theme_idx;
            self.themes_view.picker = Grid::at(idx, self.themes.len());
            self.themes_view.confirm_delete = false;
            self.ui.enter_state(UiState::ThemePicker);
        } else {
            if matches!(self.store.catalog, Catalog::Unknown | Catalog::Failed) {
                self.store.load_catalog();
            }
            self.themes_view.store.release();
            self.ui.enter_state(UiState::ThemeStore);
        }
    }

    pub fn themes_draw_bottom(&mut self) {
        let arrow = "\u{25B6}".to_string();
        let rows = [
            (self.ext(Ext::ChangeTheme), arrow.clone()),
            (self.ext(Ext::DownloadThemes), arrow),
        ];
        let (title, help) = (self.ext(Ext::Themes), self.ext(Ext::HubHelp));
        self.draw_rows(title, &rows, self.themes_view.row, help);
    }

    fn leave_grid(&mut self) {
        self.drop_thumbs();
        self.ui.exit_state();
    }

    // --- Installed themes ---

    pub fn picker_update(&mut self) {
        let down = self.input.down;
        let sel = self.themes_view.picker.sel;
        if self.themes_view.confirm_delete {
            if down & keys::A != 0 {
                self.delete_theme(sel);
            }
            if down & (keys::A | keys::B) != 0 {
                self.themes_view.confirm_delete = false;
            }
            return;
        }
        if down & keys::B != 0 {
            self.leave_grid();
            return;
        }
        // The first theme is built in.
        if down & keys::X != 0 && sel > 0 {
            self.themes_view.confirm_delete = true;
            return;
        }
        let input = self.grid_input();
        let n = self.themes.len();
        let tapped = self.themes_view.picker.update(n, input);
        if tapped || down & keys::A != 0 {
            let id = self.themes[self.themes_view.picker.sel].id.clone();
            self.use_theme(&id);
        }
        let visible = self.themes_view.picker.visible(n);
        let jobs = self.themes[visible].iter().map(|t| {
            let key = ThumbKey::Installed(t.id.clone());
            (key, Browse::InstalledThumb(Box::new(t.clone())))
        });
        self.request_thumb(jobs.collect());
    }

    fn delete_theme(&mut self, idx: usize) {
        let Some(id) = self.themes.get(idx).map(|t| t.id.clone()) else {
            return;
        };
        // An empty id would be the themes folder itself.
        if id.is_empty() {
            return;
        }
        let dir = crate::logic::path::join(crate::platform::THEMES_DIR, &id);
        // Not while an update of this theme is being written.
        let shared = self.shared.clone();
        let _guard = shared.install_lock.lock();
        if std::fs::remove_dir_all(dir).is_err() {
            return;
        }
        self.themes.remove(idx);
        self.drop_thumb(&ThumbKey::Installed(id.clone()));
        if self.theme.theme.id == id {
            self.use_theme("");
        } else {
            self.refresh_theme_idx();
        }
    }

    pub fn picker_draw_top(&mut self) {
        let Some(t) = self.themes.get(self.themes_view.picker.sel) else {
            return;
        };
        let by = if t.author.is_empty() {
            String::new()
        } else {
            format!("{} {}", self.ext(Ext::By), t.author)
        };
        let help = if self.themes_view.confirm_delete {
            self.ext(Ext::DeleteConfirm).replace("%s", &t.name)
        } else if t.id.is_empty() {
            self.ext(Ext::UseHelp).to_string()
        } else {
            self.ext(Ext::PickerHelp).to_string()
        };
        let (name, desc) = (t.name.clone(), t.description.clone());
        self.draw_details(&name, &by, &desc, &help);
        self.draw_queue();
    }

    pub fn picker_draw_bottom(&mut self) {
        let n = self.themes.len();
        let grid = &self.themes_view.picker;
        let cells: Vec<_> = grid
            .visible(n)
            .map(|i| {
                let t = &self.themes[i];
                let used = t.id == self.theme.theme.id;
                let cell = Cell {
                    key: ThumbKey::Installed(t.id.clone()),
                    name: shorten(&t.name),
                    badge: used.then(|| self.ext(Ext::InUse).to_string()),
                    progress: None,
                };
                (grid.pos(i), i == grid.sel, cell)
            })
            .collect();
        let scroll = grid.scroll;
        self.draw_grid((n, scroll), &cells);
    }

    // --- Store ---

    fn catalog(&self) -> &[StoreTheme] {
        match &self.store.catalog {
            Catalog::Ready(list) => list,
            _ => &[],
        }
    }

    fn store_status(&self, t: &StoreTheme) -> Status {
        store::status(t, &self.themes, &self.store.queue)
    }

    pub fn store_update(&mut self) {
        let down = self.input.down;
        if down & keys::B != 0 {
            self.leave_grid();
            return;
        }
        if matches!(self.store.catalog, Catalog::Failed) {
            if down & keys::A != 0 {
                self.store.load_catalog();
            }
            return;
        }
        let input = self.grid_input();
        let n = self.catalog().len();
        let tapped = self.themes_view.store.update(n, input);
        if tapped || down & keys::A != 0 {
            self.store_activate();
        }
        let visible = self.themes_view.store.visible(n);
        let jobs = self.catalog()[visible].iter().map(|t| {
            let key = ThumbKey::Store(t.id.clone());
            (key, Browse::StoreThumb(t.clone()))
        });
        let jobs = jobs.collect();
        self.request_thumb(jobs);
    }

    fn store_activate(&mut self) {
        let Some(t) = self.catalog().get(self.themes_view.store.sel).cloned() else {
            return;
        };
        match self.store_status(&t) {
            Status::Available | Status::Update | Status::Failed => self.store.queue.push(t),
            Status::Waiting(_) => self.store.queue.remove(&t.id),
            Status::Downloading(_) => self.store.cancel_current(),
            Status::Installed | Status::Local => self.use_theme(&t.id),
        }
    }

    pub fn store_draw_top(&mut self) {
        if let Some(t) = self.catalog().get(self.themes_view.store.sel) {
            let kb = t.size.div_ceil(1024);
            let info = format!(
                "{} {}  -  v{}  -  {kb} KB",
                self.ext(Ext::By),
                t.owner,
                t.version
            );
            let help = self.ext(match self.store_status(t) {
                Status::Available | Status::Failed => Ext::GetHelp,
                Status::Update => Ext::UpdateHelp,
                Status::Waiting(_) | Status::Downloading(_) => Ext::CancelHelp,
                Status::Installed | Status::Local => Ext::UseHelp,
            });
            let (name, desc) = (t.name.clone(), t.description.clone());
            self.draw_details(&name, &info, &desc, help);
        }
        self.draw_queue();
    }

    pub fn store_draw_bottom(&mut self) {
        let n = self.catalog().len();
        if n == 0 {
            let (text, help) = match self.store.catalog {
                Catalog::Failed => (Ext::StoreError, self.ext(Ext::RetryHelp)),
                Catalog::Ready(_) => (Ext::StoreEmpty, ""),
                _ => (Ext::StoreLoading, ""),
            };
            let text = self.ext(text);
            self.draw_backdrop();
            let g = &mut self.gfx;
            g.text_color(g.pal.text);
            g.text_in_box(text, 0, 0.6, 0.6, 118.0, 8.0, 312.0);
            g.text_in_box(help, 0, 0.5, 0.5, 144.0, 8.0, 312.0);
            return;
        }
        let grid = &self.themes_view.store;
        let cells: Vec<_> = grid
            .visible(n)
            .map(|i| {
                let t = &self.catalog()[i];
                let status = self.store_status(t);
                let used = self.theme.theme.id.eq_ignore_ascii_case(&t.id);
                let badge = match status {
                    Status::Available => None,
                    Status::Update => Some(self.ext(Ext::UpdateAvailable).to_string()),
                    Status::Installed | Status::Local if used => {
                        Some(self.ext(Ext::InUse).to_string())
                    }
                    Status::Installed | Status::Local => Some(self.ext(Ext::Installed).to_string()),
                    Status::Waiting(p) => Some(format!("{} ({p})", self.ext(Ext::Waiting))),
                    Status::Downloading(p) => Some(format!("{p} %")),
                    Status::Failed => Some(self.ext(Ext::Failed).to_string()),
                };
                let progress = match status {
                    Status::Downloading(p) => Some(p),
                    _ => None,
                };
                let cell = Cell {
                    key: ThumbKey::Store(t.id.clone()),
                    name: shorten(&t.name),
                    badge,
                    progress,
                };
                (grid.pos(i), i == grid.sel, cell)
            })
            .collect();
        let scroll = grid.scroll;
        self.draw_grid((n, scroll), &cells);
    }
}

/// Dark strip over the bottom of a thumbnail, filled by the progress.
fn draw_badge(g: &mut Gfx, cell: &Cell, x: f32, y: f32) {
    let Some(text) = &cell.badge else {
        return;
    };
    g.with_color(BADGE);
    g.quad(x, y, THUMB_W, 14.0);
    if let Some(p) = cell.progress {
        g.with_color(PROGRESS);
        g.quad(x, y, THUMB_W * p as f32 / 100.0, 14.0);
    }
    g.text_color(WHITE);
    g.text_in_box(text, 0, 0.4, 0.4, y + 11.0, x + 2.0, x + THUMB_W - 2.0);
}
