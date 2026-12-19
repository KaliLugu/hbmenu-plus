//! Machine à états de l'interface (port de `ui.c` et de la boucle de `drawing.c`).

pub mod background;
pub mod menu;
pub mod screens;
pub mod settings;
pub mod themes;
pub mod titleselect;

use std::sync::Arc;

use super::gfx::{img, DrawMode, Gfx};
use super::input::Input;
use super::launch;
use super::store::Store;
use super::theme::{decode, ActiveTheme};
use super::worker::{Ctx, Worker};
use super::{Shared, SETTINGS_PATH};
use crate::logic::lang::{self, StrId};
use crate::logic::settings::Settings;
use crate::logic::theme::Theme;

const STACK_DEPTH: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiState {
    Null,
    Menu,
    Error,
    Reboot,
    TitleSelect,
    NetLoader,
    NetSender,
    Settings,
    Themes,
    ThemePicker,
    ThemeStore,
}

/// Pile d'états de l'interface.
pub struct Ui {
    stack: Vec<UiState>,
    /// Une tâche du worker est en cours : l'état courant n'est pas mis à jour.
    pub busy: bool,
    should_exit: bool,
}

impl Ui {
    fn new() -> Ui {
        Ui {
            stack: vec![UiState::Null],
            busy: false,
            should_exit: false,
        }
    }

    pub fn current(&self) -> UiState {
        *self.stack.last().unwrap()
    }

    pub fn enter_state(&mut self, s: UiState) {
        self.busy = false;
        if self.current() == s || self.stack.len() >= STACK_DEPTH {
            return;
        }
        self.stack.push(s);
    }

    pub fn exit_state(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    pub fn exit_loop(&mut self) {
        self.should_exit = true;
    }
}

pub struct App {
    pub ui: Ui,
    pub input: Input,
    pub shared: Arc<Shared>,
    pub worker: Worker,
    pub irrst: bool,
    pub system_model: u8,
    pub hb_kill: ctru_sys::Handle,
    pub lang: usize,
    pub menu: menu::MenuView,
    pub bg: background::Background,
    pub error: (String, String),
    pub rebooting: bool,
    pub title_select: titleselect::TitleSelect,
    pub settings: Settings,
    pub settings_view: settings::SettingsView,
    pub themes: Vec<Theme>,
    pub theme: ActiveTheme,
    pub theme_switch: settings::ThemeSwitch,
    pub themes_view: themes::ThemesView,
    pub store: Store,
    /// Message de la mise à jour automatique, sur l'écran du haut.
    pub update_notice: Option<String>,
    /// En dernier : les textures des autres champs sont libérées avant citro3d.
    pub gfx: Gfx,
}

impl App {
    pub fn new(
        gfx: Gfx,
        shared: Arc<Shared>,
        worker: Worker,
        irrst: bool,
        system_model: u8,
    ) -> App {
        let version = format!("{} \u{E01D} {}", shared.loader.name, env!("HBMENU_VERSION"));
        let user_settings = Settings::load(SETTINGS_PATH);
        let (themes, theme_idx) = settings::load_themes(shared.lang, &user_settings);
        let theme = ActiveTheme::new(themes[0].clone(), &user_settings);
        let mut app = App {
            ui: Ui::new(),
            input: Input::default(),
            gfx,
            lang: shared.lang,
            shared,
            worker,
            irrst,
            system_model,
            hb_kill: launch::hb_kill_handle(),
            menu: menu::MenuView::default(),
            bg: background::Background::new(version),
            error: (String::new(), String::new()),
            rebooting: false,
            title_select: titleselect::TitleSelect::default(),
            settings: user_settings,
            settings_view: settings::SettingsView::default(),
            themes,
            theme,
            theme_switch: settings::ThemeSwitch::default(),
            themes_view: themes::ThemesView::default(),
            store: Store::default(),
            update_notice: None,
        };
        // Au démarrage, rien n'est encore affiché : pas besoin d'attendre un thread.
        app.settings_view.theme_idx = theme_idx;
        let t = app.themes[theme_idx].clone();
        let images = decode(&t);
        app.theme_decoded(0, t, images);
        app
    }

    pub fn str(&self, id: StrId) -> &'static str {
        lang::get(self.lang, id)
    }

    /// Envoie une tâche au worker et passe en mode « occupé ».
    pub fn schedule(&mut self, job: impl FnOnce(&Ctx) + Send + 'static) {
        self.ui.busy = true;
        self.worker.schedule(Box::new(job));
    }

    /// Affiche un écran d'erreur (port de `errorScreen`).
    pub fn error_screen(&mut self, title: String, msg: String) {
        self.error = (title, msg);
        self.ui.enter_state(UiState::Error);
    }

    /// Une trame de logique ; `false` pour quitter.
    pub fn update(&mut self) -> bool {
        self.input = Input::scan(self.irrst);
        while let Some(effect) = self.worker.try_recv() {
            effect(self);
        }
        self.store_pump();
        self.bg.update(&self.input, self.gfx.frames);

        if !self.ui.busy {
            match self.ui.current() {
                UiState::Menu => self.menu_update(),
                UiState::Error => self.error_update(),
                UiState::Reboot => self.reboot_update(),
                UiState::TitleSelect => self.title_select_update(),
                UiState::NetLoader => self.netloader_update(),
                UiState::NetSender => self.netsender_update(),
                UiState::Settings => self.settings_update(),
                UiState::Themes => self.themes_update(),
                UiState::ThemePicker => self.picker_update(),
                UiState::ThemeStore => self.store_update(),
                UiState::Null => {}
            }
        }
        !self.ui.should_exit
    }

    /// Une trame de rendu (port de `drawingFrame`).
    pub fn draw_frame(&mut self) {
        let iod = unsafe { ctru_sys::osGet3DSliderState() } / 3.0;
        self.gfx.begin_frame();
        self.load_theme_images();

        self.gfx.draw_on(0);
        self.draw_top(-iod);
        if iod > 0.0 {
            self.gfx.draw_on(1);
            self.draw_top(iod);
        }

        self.gfx.draw_on(2);
        self.draw_bottom();
        self.gfx.end_frame();
    }

    fn draw_top(&mut self, iod: f32) {
        if iod <= 0.0 {
            self.gfx.set_projection_top();
        }
        self.bg.draw_top(&mut self.gfx, iod, &self.theme);
        match self.ui.current() {
            UiState::Menu => self.menu_draw_top(),
            UiState::Settings | UiState::Themes => self.settings_draw_top(),
            UiState::ThemePicker => self.picker_draw_top(),
            UiState::ThemeStore => self.store_draw_top(),
            _ => {}
        }
        if self.ui.current() == UiState::Menu {
            self.update_notice_draw_top();
        }
        self.gfx.set_mode(DrawMode::Drawing);
        self.gfx.set_z(0.0);
        self.gfx.fade_overlay(400.0, 240.0);
    }

    fn update_notice_draw_top(&mut self) {
        let Some(msg) = &self.update_notice else {
            return;
        };
        let g = &mut self.gfx;
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.4);
        g.with_color(g.pal.bar);
        g.quad(0.0, 22.0, 400.0, 22.0);
        g.text_color(g.pal.text);
        g.text_in_box(msg, 0, 0.5, 0.5, 38.0, 8.0, 392.0);
    }

    fn draw_bottom(&mut self) {
        self.gfx.set_projection_bottom();
        self.bg.draw_bottom(&mut self.gfx, &self.theme);
        match self.ui.current() {
            UiState::Menu => self.menu_draw_bottom(),
            UiState::Error => self.error_draw_bottom(),
            UiState::Reboot => self.reboot_draw_bottom(),
            UiState::TitleSelect => self.title_select_draw_bottom(),
            UiState::NetLoader => self.netloader_draw_bottom(),
            UiState::NetSender => self.netsender_draw_bottom(),
            UiState::Settings => self.settings_draw_bottom(),
            UiState::Themes => self.themes_draw_bottom(),
            UiState::ThemePicker => self.picker_draw_bottom(),
            UiState::ThemeStore => self.store_draw_bottom(),
            UiState::Null => {}
        }

        if self.ui.busy {
            // Icône « occupé »
            let g = &mut self.gfx;
            g.set_mode(DrawMode::Drawing);
            g.set_z(0.0);
            g.with_color(g.pal.panel);
            g.quad(0.0, 80.0, 320.0, 100.0);
            for i in 0..8 {
                let angle = (i as f32 / 8.0 + g.busy_counter) * core::f32::consts::TAU;
                let x = 320.0 / 2.0 + 24.0 * angle.cos();
                let y = 240.0 / 2.0 + 24.0 * angle.sin();
                g.image_draw(img::LOADING, 0xFFFF_FFFF, x - 4.0, y - 4.0);
            }
            g.busy_counter += g.frames as f32 * 0.5 / 60.0;
            g.text_color(g.pal.text);
            let s = lang::get(self.lang, StrId::Loading);
            g.text_in_box(s, 0, 0.5, 0.5, 170.0, 0.0, 320.0);
        }

        self.gfx.fade_overlay(320.0, 240.0);
    }
}
