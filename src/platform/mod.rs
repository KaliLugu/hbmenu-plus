//! Partie 3DS : services système, rendu, interface et lancement.

pub mod gfx;
pub mod http;
pub mod input;
pub mod launch;
pub mod net;
pub mod soc;
pub mod store;
pub mod sys;
pub mod text;
pub mod theme;
pub mod titles;
pub mod ui;
pub mod update;
pub mod worker;

use std::sync::{Arc, Mutex, RwLock};

use ctru_sys as csys;

use crate::logic::menu::{self, MenuEntry};
use launch::Loader;
use net::NetState;
use titles::Titles;

/// Dossier de départ, jamais traité comme un bundle.
pub const START_DIR: &str = "sdmc:/3ds";
pub const ROOT_BASE: &str = "sdmc:";
pub const FILEASSOC_DIR: &str = "sdmc:/config/3ds-hbmenu/fileassoc";
pub const THEMES_DIR: &str = "sdmc:/config/3ds-hbmenu/themes";
pub const SETTINGS_PATH: &str = "sdmc:/config/3ds-hbmenu/settings.cfg";

/// État partagé entre l'interface et le worker.
pub struct Shared {
    pub loader: Loader,
    pub lang: usize,
    pub titles: Mutex<Titles>,
    pub assocs: RwLock<Arc<Vec<MenuEntry>>>,
    pub netloader: NetState,
    pub netsender: NetState,
    /// Held while the update replaces the `.3dsx` or a theme is written.
    pub install_lock: Mutex<()>,
}

fn system_info() -> (u8, usize) {
    let mut model = 0u8;
    let mut lang = crate::logic::lang::LANG_EN;
    unsafe {
        if sys::succeeded(csys::cfguInit()) {
            if sys::failed(csys::CFGU_GetSystemModel(&mut model)) {
                model = 0;
            }
            let mut l = 0u8;
            if sys::succeeded(csys::CFGU_GetSystemLanguage(&mut l)) {
                lang = l as usize;
            }
            csys::cfguExit();
        }
    }
    (model, lang)
}

/// Point d'entrée (port de `main.c`).
pub fn run() {
    unsafe { csys::osSetSpeedupEnable(true) };
    let romfs = ctru::services::romfs::RomFS::new().unwrap_or_else(|_| sys::panic_break());

    menu::ensure_startup_dirs(ROOT_BASE);
    unsafe {
        csys::hidSetRepeatParameters(20, 10);
        let _ = csys::ptmuInit();
    }
    let irrst = sys::succeeded(unsafe { csys::irrstInit() });
    let (system_model, lang) = system_info();

    let gfx = gfx::Gfx::new();
    // La RomFS ne sert qu'à charger l'atlas : la démonter referme le `.3dsx`,
    // que la mise à jour peut alors remplacer.
    drop(romfs);
    let shared = Arc::new(Shared {
        loader: Loader::init(),
        lang,
        titles: Mutex::new(Titles::default()),
        assocs: RwLock::new(Arc::new(Vec::new())),
        netloader: NetState::default(),
        netsender: NetState::default(),
        install_lock: Mutex::new(()),
    });
    let worker = worker::Worker::spawn(shared.clone());

    let mut app = ui::App::new(gfx, shared.clone(), worker, irrst, system_model);
    app.schedule(ui::menu::startup_job);
    if app.settings.auto_update {
        update::spawn(shared.clone(), app.worker.effect_sender());
    }

    while unsafe { csys::aptMainLoop() } {
        if !app.update() {
            break;
        }
        app.draw_frame();
    }

    shared.netloader.cancel();
    shared.netsender.cancel();
    app.worker.shutdown();
    app.store.shutdown();
    // Do not quit while the `.3dsx` or a theme is being written.
    let _install = shared.install_lock.lock();
    shared.loader.deinit();
    drop(app);
    unsafe {
        if irrst {
            csys::irrstExit();
        }
        csys::ptmuExit();
    }
}
