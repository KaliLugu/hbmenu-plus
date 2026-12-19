//! Settings menu (wrench button): themes section, effects and updates.

use super::{App, UiState};
use crate::logic::lang::{self, Ext};
use crate::logic::settings::Settings;
use crate::logic::theme::{self, Theme};
use crate::platform::gfx::DrawMode;
use crate::platform::store::low_priority;
use crate::platform::sys::keys;
use crate::platform::theme::{decode, ActiveTheme, Decoded};
use crate::platform::{SETTINGS_PATH, THEMES_DIR};

const ROWS: usize = 6;
const ROW_Y: f32 = 48.0;
const ROW_H: f32 = 28.0;

#[derive(Default)]
pub struct SettingsView {
    sel: usize,
    /// Index dans `App::themes` du thème affiché.
    pub theme_idx: usize,
}

/// Changement de thème en cours.
#[derive(Default)]
pub struct ThemeSwitch {
    /// Numéro du dernier choix : les décodages plus anciens sont ignorés.
    gen: u32,
    /// Images décodées dont les textures restent à créer.
    upload: Option<Decoded>,
    /// Essais restants pour créer ces textures.
    tries: u8,
}

/// Row of a settings list under the stylus.
pub fn row_at(x: f32, y: f32, rows: usize) -> Option<usize> {
    let row = ((y - ROW_Y) / ROW_H).floor();
    ((8.0..312.0).contains(&x) && row >= 0.0 && (row as usize) < rows).then_some(row as usize)
}

/// Thème intégré + thèmes installés, et index de celui choisi.
pub fn load_themes(lang: usize, settings: &Settings) -> (Vec<Theme>, usize) {
    let mut themes = vec![Theme::builtin(lang::ext(lang, Ext::DefaultTheme))];
    themes.extend(theme::scan(THEMES_DIR));
    let idx = themes
        .iter()
        .position(|t| t.id == settings.theme)
        .unwrap_or(0);
    (themes, idx)
}

impl App {
    pub fn ext(&self, id: Ext) -> &'static str {
        lang::ext(self.lang, id)
    }

    /// Choisit le thème `idx`. Ses images sont décodées sur un autre thread
    /// (plusieurs PNG : l'interface gèlerait) ; l'ancien thème reste affiché
    /// d'ici là, puis `theme_decoded` fait l'échange.
    pub fn apply_theme(&mut self, idx: usize) {
        let idx = idx.min(self.themes.len().saturating_sub(1));
        let Some(t) = self.themes.get(idx).cloned() else {
            return;
        };
        self.settings_view.theme_idx = idx;
        self.settings.theme = t.id.clone();
        let sw = &mut self.theme_switch;
        sw.gen = sw.gen.wrapping_add(1);
        sw.upload = None;
        let gen = sw.gen;

        let effects = self.worker.effect_sender();
        let job = t.clone();
        let spawned = std::thread::Builder::new()
            .name("theme".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                low_priority();
                let images = decode(&job);
                let _ = effects.send(Box::new(move |app: &mut App| {
                    app.theme_decoded(gen, job, images)
                }));
            });
        if spawned.is_err() {
            let images = decode(&t);
            self.theme_decoded(gen, t, images);
        }
    }

    /// Les images du thème choisi sont prêtes : il remplace l'ancien, dont
    /// les textures sont libérées avant que `load_theme_images` crée les
    /// nouvelles (les deux ne tiennent pas toujours ensemble en mémoire).
    pub fn theme_decoded(&mut self, gen: u32, t: Theme, images: Decoded) {
        // Un autre thème a été choisi entre-temps.
        if gen != self.theme_switch.gen {
            return;
        }
        let new = ActiveTheme::new(t, &self.settings);
        self.gfx.pal = new.theme.palette;
        let old = std::mem::replace(&mut self.theme, new);
        old.release(&mut self.gfx);
        self.theme_switch.upload = Some(images);
        self.theme_switch.tries = 2;
    }

    /// Appelé juste après `begin_frame`, quand les textures libérées le sont
    /// vraiment. Si une texture ne passe pas, les miniatures sont libérées et
    /// l'envoi réessayé à la trame suivante.
    pub fn load_theme_images(&mut self) {
        let Some(images) = self.theme_switch.upload.take() else {
            return;
        };
        self.theme_switch.tries = self.theme_switch.tries.saturating_sub(1);
        if !self.theme.upload(&images) && self.theme_switch.tries > 0 {
            self.drop_thumbs();
            self.theme_switch.upload = Some(images);
        }
    }

    pub fn settings_open(&mut self) {
        self.settings_view.sel = 0;
        self.ui.enter_state(UiState::Settings);
    }

    fn settings_change(&mut self) {
        let s = &mut self.settings;
        match self.settings_view.sel {
            0 => {
                self.themes_open();
                return;
            }
            1 => s.wave = !s.wave,
            2 => s.bubbles = !s.bubbles,
            3 => s.logo_motion = !s.logo_motion,
            4 => s.clock = !s.clock,
            _ => {
                s.auto_update = !s.auto_update;
                return;
            }
        }
        self.theme.effects = self.settings.effective(&self.theme.theme.effects);
    }

    pub fn settings_update(&mut self) {
        let inp = self.input;
        let dirs = keys::UP | keys::DOWN | keys::LEFT | keys::RIGHT;
        let down = inp.down | (inp.down_repeat & dirs);

        if down & keys::B != 0 {
            let _ = self.settings.save(SETTINGS_PATH);
            self.ui.exit_state();
            return;
        }
        let v = &mut self.settings_view;
        if down & keys::UP != 0 {
            v.sel = (v.sel + ROWS - 1) % ROWS;
        }
        if down & keys::DOWN != 0 {
            v.sel = (v.sel + 1) % ROWS;
        }
        if down & keys::TOUCH != 0 {
            let (x, y) = (inp.touch.0 as f32, inp.touch.1 as f32);
            if let Some(row) = row_at(x, y, ROWS) {
                if v.sel == row {
                    self.settings_change();
                } else {
                    v.sel = row;
                }
            }
            return;
        }
        // The first row opens a section: ◀ does nothing there.
        let toggle = v.sel != 0 && down & keys::LEFT != 0;
        if toggle || down & (keys::RIGHT | keys::A) != 0 {
            self.settings_change();
        }
    }

    fn toggle_label(&self, user: bool, theme: bool) -> &'static str {
        match (user, theme) {
            (true, true) => self.ext(Ext::On),
            (true, false) => self.ext(Ext::OffByTheme),
            _ => self.ext(Ext::Off),
        }
    }

    pub fn settings_draw_top(&mut self) {
        let t = &self.theme.theme;
        let by = if t.author.is_empty() {
            String::new()
        } else {
            format!("{} {}", self.ext(Ext::By), t.author)
        };
        let (name, desc) = (t.name.clone(), t.description.clone());
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(g.pal.panel);
        g.quad(0.0, 150.0, 400.0, 90.0);
        g.text_color(g.pal.text);
        g.text_in_box(&name, 0, 0.75, 0.75, 176.0, 8.0, 392.0);
        g.text_in_box(&by, 0, 0.5, 0.5, 196.0, 8.0, 392.0);
        g.text_in_box(&desc, 0, 0.45, 0.45, 222.0, 8.0, 392.0);
    }

    pub fn settings_draw_bottom(&mut self) {
        let s = &self.settings;
        let fx = self.theme.theme.effects;
        let rows: [(&str, String); ROWS] = [
            (
                self.ext(Ext::Themes),
                format!("{}  \u{25B6}", self.theme.theme.name),
            ),
            (
                self.ext(Ext::Wave),
                self.toggle_label(s.wave, fx.wave).into(),
            ),
            (
                self.ext(Ext::Bubbles),
                self.toggle_label(s.bubbles, fx.bubbles).into(),
            ),
            (
                self.ext(Ext::LogoMotion),
                self.toggle_label(s.logo_motion, fx.logo_motion).into(),
            ),
            (
                self.ext(Ext::Clock),
                self.toggle_label(s.clock, fx.clock).into(),
            ),
            (
                self.ext(Ext::AutoUpdate),
                self.toggle_label(s.auto_update, true).into(),
            ),
        ];
        let (title, help, sel) = (
            self.ext(Ext::Settings),
            self.ext(Ext::SettingsHelp),
            self.settings_view.sel,
        );

        self.draw_rows(title, &rows, sel, help);
    }

    /// Titled list of `label  value` rows on the bottom screen.
    pub fn draw_rows(&mut self, title: &str, rows: &[(&str, String)], sel: usize, help: &str) {
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(g.pal.panel);
        g.quad(0.0, 8.0, 320.0, 224.0);
        g.text_color(g.pal.text);
        g.text_in_box(title, 0, 0.75, 0.75, 34.0, 8.0, 312.0);

        for (i, (label, value)) in rows.iter().enumerate() {
            let y = ROW_Y + i as f32 * ROW_H;
            if i == sel {
                g.with_color(g.pal.selection);
                g.quad(8.0, y + 2.0, 304.0, ROW_H - 4.0);
            }
            g.text_color(g.pal.text);
            g.text_in_box(label, -1, 0.55, 0.55, y + 19.0, 16.0, 160.0);
            g.text_in_box(value, 1, 0.55, 0.55, y + 19.0, 140.0, 304.0);
        }
        g.text_in_box(help, 0, 0.45, 0.45, 224.0, 8.0, 312.0);
    }
}
