//! Mise à jour automatique depuis les releases GitHub (client `http`, libcurl).
//!
//! Au démarrage, un thread interroge `releases/latest`. S'il n'y a pas de
//! release, pas de réseau, ou rien de plus récent, il ne fait rien et
//! n'affiche rien. Sinon il télécharge `boot.3dsx`, le vérifie, et remplace
//! le `.3dsx` en cours d'exécution (l'ancien reste en `.bak`). La nouvelle
//! version est utilisée au prochain lancement.

use core::ffi::CStr;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use super::http::{Http, HttpError};
use super::worker::Effect;
use super::Shared;
use crate::logic::lang::{self, Ext};
use crate::logic::update::{self, Release, MAX_SIZE, REPO};

/// Le Wi-Fi peut ne pas être encore connecté au lancement.
const ATTEMPTS: usize = 3;
const RETRY_DELAY: Duration = Duration::from_secs(5);

/// Lance la vérification en arrière-plan.
pub fn spawn(shared: Arc<Shared>, effects: Sender<Effect>) {
    let _ = std::thread::Builder::new()
        .name("update".into())
        .stack_size(256 * 1024)
        .spawn(move || run(&shared, &effects));
}

enum Notice {
    Downloading,
    Installed,
    Failed,
}

fn notify(effects: &Sender<Effect>, notice: Notice, tag: &str) {
    let tag = tag.to_string();
    let _ = effects.send(Box::new(move |app| {
        let id = match notice {
            Notice::Downloading => Ext::UpdateDownloading,
            Notice::Installed => Ext::UpdateInstalled,
            Notice::Failed => Ext::UpdateFailed,
        };
        app.update_notice = Some(lang::ext(app.lang, id).replace("%s", &tag));
    }));
}

fn run(shared: &Shared, effects: &Sender<Effect>) {
    // TLS runs on the application core: keep the UI responsive.
    super::store::low_priority();
    let current = env!("HBMENU_VERSION");
    // Build de développement (`v1.2.3-4-gabc`) : on ne l'écrase jamais.
    if update::parse_version(current).is_none() {
        return;
    }
    let Some(target) = target_path() else {
        return;
    };
    let Some(mut http) = Http::init() else {
        return;
    };

    let api = update::latest_release_url(REPO);
    let mut body = None;
    for attempt in 0..ATTEMPTS {
        match http.get(&api, "application/vnd.github+json", 1024 * 1024) {
            Ok(b) => {
                body = Some(b);
                break;
            }
            // 404 : aucune release publiée. Autre code : rien à faire non plus.
            Err(HttpError::Status(_) | HttpError::TooLarge | HttpError::Cancelled) => return,
            Err(HttpError::Network) if attempt + 1 < ATTEMPTS => std::thread::sleep(RETRY_DELAY),
            Err(HttpError::Network) => return,
        }
    }
    let Some(body) = body else {
        return;
    };
    let Some(release) = update::available(current, &String::from_utf8_lossy(&body)) else {
        return;
    };

    notify(effects, Notice::Downloading, &release.tag);
    let notice = match install(&mut http, shared, &release, &target) {
        Ok(()) => Notice::Installed,
        Err(()) => Notice::Failed,
    };
    notify(effects, notice, &release.tag);
}

/// Chemin du `.3dsx` en cours d'exécution, s'il est sur la SD.
///
/// Lancé par 3dslink (`3dslink:/…`) : pas de mise à jour. Sans argv (démarré
/// par Rosalina) : `sdmc:/boot.3dsx`, comme `__romfs_path`.
fn target_path() -> Option<String> {
    let argv0 = unsafe {
        if super::sys::__system_argc > 0 && !super::sys::__system_argv.is_null() {
            let p = *super::sys::__system_argv;
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
        } else {
            None
        }
    };
    let path = argv0.unwrap_or_else(|| "sdmc:/boot.3dsx".to_string());
    let ok = path.starts_with("sdmc:/") && path.ends_with(".3dsx");
    (ok && std::fs::metadata(&path).is_ok_and(|m| m.is_file())).then_some(path)
}

fn install(http: &mut Http, shared: &Shared, release: &Release, target: &str) -> Result<(), ()> {
    let bytes = http.get(&release.url, "application/octet-stream", MAX_SIZE);
    let bytes = bytes.map_err(|_| ())?;
    if !update::valid_3dsx(&bytes, release.size) {
        return Err(());
    }

    // Empêche de quitter le launcher entre les deux renommages.
    let _guard = shared.install_lock.lock();
    let new = format!("{target}.new");
    let bak = format!("{target}.bak");
    if std::fs::write(&new, &bytes).is_err() {
        let _ = std::fs::remove_file(&new);
        return Err(());
    }
    let _ = std::fs::remove_file(&bak);
    if std::fs::rename(target, &bak).is_err() {
        let _ = std::fs::remove_file(&new);
        return Err(());
    }
    if std::fs::rename(&new, target).is_err() {
        let _ = std::fs::rename(&bak, target);
        return Err(());
    }
    Ok(())
}
