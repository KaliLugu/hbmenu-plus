//! Mise à jour automatique depuis les releases GitHub (service `httpc`).
//!
//! Au démarrage, un thread interroge `releases/latest`. S'il n'y a pas de
//! release, pas de réseau, ou rien de plus récent, il ne fait rien et
//! n'affiche rien. Sinon il télécharge `boot.3dsx`, le vérifie, et remplace
//! le `.3dsx` en cours d'exécution (l'ancien reste en `.bak`). La nouvelle
//! version est utilisée au prochain lancement.

use core::ffi::{c_char, CStr};
use std::ffi::CString;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use ctru_sys as sys;

use super::sys::{failed, succeeded};
use super::worker::Effect;
use super::Shared;
use crate::logic::lang::{self, Ext};
use crate::logic::update::{self, Release, MAX_SIZE, REPO};

const USER_AGENT: &str = concat!("hbc-rs/", env!("CARGO_PKG_VERSION"));
/// `HTTPC_RESULTCODE_DOWNLOADPENDING` : il reste des données à lire.
const DOWNLOAD_PENDING: sys::Result = 0xD840_A02Bu32 as i32;
const MAX_REDIRECTS: usize = 5;
const CHUNK: usize = 0x4000;
/// Le Wi-Fi peut ne pas être encore connecté au lancement.
const ATTEMPTS: usize = 3;
const RETRY_DELAY: Duration = Duration::from_secs(5);

/// Lance la vérification en arrière-plan.
pub fn spawn(shared: Arc<Shared>, effects: Sender<Effect>) {
    let _ = std::thread::Builder::new()
        .name("update".into())
        .stack_size(64 * 1024)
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
    let current = env!("HBMENU_VERSION");
    // Build de développement (`v1.2.3-4-gabc`) : on ne l'écrase jamais.
    if update::parse_version(current).is_none() {
        return;
    }
    let Some(target) = target_path() else {
        return;
    };
    let Some(_http) = Http::init() else {
        return;
    };

    let api = update::latest_release_url(REPO);
    let mut body = None;
    for attempt in 0..ATTEMPTS {
        match get(&api, "application/vnd.github+json", 1024 * 1024) {
            Ok(b) => {
                body = Some(b);
                break;
            }
            // 404 : aucune release publiée. Autre code : rien à faire non plus.
            Err(HttpError::Status(_)) | Err(HttpError::TooLarge) => return,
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
    let notice = match install(shared, &release, &target) {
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

fn install(shared: &Shared, release: &Release, target: &str) -> Result<(), ()> {
    let bytes = get(&release.url, "application/octet-stream", MAX_SIZE).map_err(|_| ())?;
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

// --- Client HTTP(S) minimal sur httpc ---

enum HttpError {
    Network,
    Status(u32),
    TooLarge,
}

struct Http;

impl Http {
    fn init() -> Option<Http> {
        succeeded(unsafe { sys::httpcInit(0) }).then_some(Http)
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        unsafe { sys::httpcExit() };
    }
}

struct Context(sys::httpcContext);

impl Context {
    fn open(url: &str, accept: &str) -> Result<Context, HttpError> {
        let url = CString::new(url).map_err(|_| HttpError::Network)?;
        let accept = CString::new(accept).map_err(|_| HttpError::Network)?;
        let agent = CString::new(USER_AGENT).unwrap();
        let mut raw: sys::httpcContext = unsafe { core::mem::zeroed() };
        let r = unsafe { sys::httpcOpenContext(&mut raw, sys::HTTPC_METHOD_GET, url.as_ptr(), 1) };
        if failed(r) {
            return Err(HttpError::Network);
        }
        let mut ctx = Context(raw);
        let c = &mut ctx.0;
        unsafe {
            // Le magasin de certificats de la console ne connaît pas les AC
            // actuelles de GitHub : vérification désactivée (comme les autres
            // updaters 3DS). Le fichier est contrôlé après téléchargement.
            let _ = sys::httpcSetSSLOpt(c, sys::SSLCOPT_DisableVerify as u32);
            let _ = sys::httpcSetKeepAlive(c, sys::HTTPC_KEEPALIVE_ENABLED);
            let _ = sys::httpcAddRequestHeaderField(c, c"User-Agent".as_ptr(), agent.as_ptr());
            let _ = sys::httpcAddRequestHeaderField(c, c"Accept".as_ptr(), accept.as_ptr());
            if failed(sys::httpcBeginRequest(c)) {
                return Err(HttpError::Network);
            }
        }
        Ok(ctx)
    }

    fn status(&mut self) -> Result<u32, HttpError> {
        let mut code = 0u32;
        if failed(unsafe { sys::httpcGetResponseStatusCode(&mut self.0, &mut code) }) {
            return Err(HttpError::Network);
        }
        Ok(code)
    }

    fn header(&mut self, name: &CStr) -> Option<String> {
        let mut buf = [0u8; 2048];
        let r = unsafe {
            sys::httpcGetResponseHeader(
                &mut self.0,
                name.as_ptr(),
                buf.as_mut_ptr().cast::<c_char>(),
                buf.len() as u32,
            )
        };
        if failed(r) {
            return None;
        }
        let s = CStr::from_bytes_until_nul(&buf).ok()?;
        Some(s.to_string_lossy().into_owned())
    }

    fn body(&mut self, max: usize) -> Result<Vec<u8>, HttpError> {
        let mut buf = Vec::new();
        loop {
            let start = buf.len();
            buf.resize(start + CHUNK, 0);
            let mut read = 0u32;
            let r = unsafe {
                sys::httpcDownloadData(
                    &mut self.0,
                    buf[start..].as_mut_ptr(),
                    CHUNK as u32,
                    &mut read,
                )
            };
            buf.truncate(start + (read as usize).min(CHUNK));
            if buf.len() > max {
                return Err(HttpError::TooLarge);
            }
            if r == DOWNLOAD_PENDING {
                continue;
            }
            if failed(r) {
                return Err(HttpError::Network);
            }
            return Ok(buf);
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            let _ = sys::httpcCloseContext(&mut self.0);
        }
    }
}

/// GET en suivant les redirections (les assets GitHub redirigent vers un CDN).
fn get(url: &str, accept: &str, max: usize) -> Result<Vec<u8>, HttpError> {
    let mut url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let mut ctx = Context::open(&url, accept)?;
        match ctx.status()? {
            200 => return ctx.body(max),
            301 | 302 | 303 | 307 | 308 => {
                let next = ctx.header(c"Location").ok_or(HttpError::Network)?;
                if !next.starts_with("https://") {
                    return Err(HttpError::Network);
                }
                url = next;
            }
            code => return Err(HttpError::Status(code)),
        }
    }
    Err(HttpError::Network)
}
