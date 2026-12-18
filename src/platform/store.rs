//! Background threads of the theme store.
//!
//! - `downloads` downloads and installs themes, one at a time;
//! - `browse` fetches the catalog and prepares the thumbnails, so both keep
//!   working during a download.
//!
//! They send their results to the UI as effects. The queue itself belongs to
//! the UI (`App::store_pump`), which hands out one job at a time.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use ctru_sys as sys;

use super::http::{Http, HttpError};
use super::worker::Effect;
use super::{Shared, THEMES_DIR};
use crate::logic::image::{self, Rgba};
use crate::logic::store::{self, Queue, StoreTheme};
use crate::logic::theme::Theme;
use crate::logic::thumb;

/// Lowest priority. On the 3DS a thread is only interrupted by a more important
/// one: at the default priority, decoding an image would freeze the UI.
const PRIORITY: i32 = 0x3F;
const STACK: usize = 256 * 1024;
/// How long quitting waits for a transfer to notice it was cancelled.
const QUIT_STEPS: usize = 200;
const QUIT_STEP: Duration = Duration::from_millis(10);

#[derive(Default)]
pub enum Catalog {
    #[default]
    Unknown,
    Loading,
    Failed,
    Ready(Vec<StoreTheme>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThumbKey {
    Installed(String),
    Store(String),
}

/// Pixels in texture order: only the main thread can create textures.
pub type Tiles = Vec<u32>;

pub enum Browse {
    Catalog,
    StoreThumb(StoreTheme),
    InstalledThumb(Box<Theme>),
}

struct Download {
    theme: StoreTheme,
    cancel: Arc<AtomicBool>,
}

struct Threads {
    downloads: Sender<Download>,
    browse: Sender<Browse>,
    handles: Vec<JoinHandle<()>>,
}

#[derive(Default)]
pub struct Store {
    pub catalog: Catalog,
    pub queue: Queue,
    threads: Option<Threads>,
    /// Stops the current download.
    cancel: Arc<AtomicBool>,
    quit: Arc<AtomicBool>,
}

pub(super) fn low_priority() {
    unsafe {
        let _ = sys::svcSetThreadPriority(sys::CUR_THREAD_HANDLE, PRIORITY);
    }
}

impl Store {
    /// Starts the threads, the first time the themes section is opened.
    pub fn start(&mut self, shared: &Arc<Shared>, effects: &Sender<Effect>) {
        if self.threads.is_some() {
            return;
        }
        let (downloads, drx) = channel();
        let (browse, brx) = channel();
        let (shared, fx, quit) = (shared.clone(), effects.clone(), self.quit.clone());
        let d = std::thread::Builder::new()
            .name("downloads".into())
            .stack_size(STACK)
            .spawn(move || download_loop(&shared, &fx, &quit, drx));
        let (fx, quit) = (effects.clone(), self.quit.clone());
        let b = std::thread::Builder::new()
            .name("browse".into())
            .stack_size(STACK)
            .spawn(move || browse_loop(&fx, &quit, brx));
        if let (Ok(d), Ok(b)) = (d, b) {
            self.threads = Some(Threads {
                downloads,
                browse,
                handles: vec![d, b],
            });
        }
    }

    /// `false` if the threads could not be started.
    pub fn browse(&self, job: Browse) -> bool {
        self.threads
            .as_ref()
            .is_some_and(|t| t.browse.send(job).is_ok())
    }

    pub fn load_catalog(&mut self) {
        self.catalog = if self.browse(Browse::Catalog) {
            Catalog::Loading
        } else {
            Catalog::Failed
        };
    }

    /// Gives the next theme in the queue to the thread, if it is free.
    pub fn start_next_download(&mut self) {
        let Some(theme) = self.queue.start_next() else {
            return;
        };
        self.cancel = Arc::new(AtomicBool::new(false));
        let job = Download {
            theme,
            cancel: self.cancel.clone(),
        };
        let sent = self
            .threads
            .as_ref()
            .is_some_and(|t| t.downloads.send(job).is_ok());
        if !sent {
            self.queue.finish(true);
        }
    }

    pub fn cancel_current(&self) {
        self.cancel.store(true, SeqCst);
    }

    /// Cancels everything. A thread stuck in the network is left behind: it can
    /// no longer write to the SD card (`Shared::install_lock`).
    pub fn shutdown(&mut self) {
        self.quit.store(true, SeqCst);
        self.cancel_current();
        let Some(t) = self.threads.take() else {
            return;
        };
        drop((t.downloads, t.browse));
        for _ in 0..QUIT_STEPS {
            if t.handles.iter().all(JoinHandle::is_finished) {
                break;
            }
            std::thread::sleep(QUIT_STEP);
        }
    }
}

enum Failure {
    Cancelled,
    Error,
}

fn download_loop(
    shared: &Shared,
    effects: &Sender<Effect>,
    quit: &AtomicBool,
    jobs: Receiver<Download>,
) {
    low_priority();
    let mut http = None;
    for job in jobs {
        if quit.load(SeqCst) {
            return;
        }
        http = http.or_else(Http::init);
        let result = match &mut http {
            Some(h) => download(h, shared, effects, quit, &job),
            None => Err(Failure::Error),
        };
        let _ = effects.send(Box::new(move |app| {
            app.store
                .queue
                .finish(matches!(result, Err(Failure::Error)));
            if let Ok(theme) = result {
                app.theme_installed(theme);
            }
        }));
    }
}

fn download(
    http: &mut Http,
    shared: &Shared,
    effects: &Sender<Effect>,
    quit: &AtomicBool,
    job: &Download,
) -> Result<Theme, Failure> {
    let t = &job.theme;
    let stopped = || job.cancel.load(SeqCst) || quit.load(SeqCst);
    let mut progress = |got: usize| {
        let _ = effects.send(Box::new(move |app| app.store.queue.progress(got)));
        !stopped()
    };
    if stopped() {
        return Err(Failure::Cancelled);
    }
    let zip = http
        .get_with(&t.zip_url(), "*/*", store::MAX_ZIP, &mut progress)
        .map_err(|e| match e {
            HttpError::Cancelled => Failure::Cancelled,
            _ => Failure::Error,
        })?;
    let files = store::open_zip(t, &zip).ok_or(Failure::Error)?;

    let _guard = shared.install_lock.lock();
    if stopped() {
        return Err(Failure::Cancelled);
    }
    store::install(THEMES_DIR, t, &files).map_err(|_| Failure::Error)
}

fn browse_loop(effects: &Sender<Effect>, quit: &AtomicBool, jobs: Receiver<Browse>) {
    low_priority();
    let mut http = None;
    for job in jobs {
        if quit.load(SeqCst) {
            return;
        }
        let mut get = |url: &str, max: usize| {
            http = http.take().or_else(Http::init);
            let h = http.as_mut()?;
            let body = h.get_with(url, "*/*", max, &mut |_| !quit.load(SeqCst));
            body.ok()
        };
        let effect: Effect = match job {
            Browse::Catalog => {
                let url = format!("{}{}", store::BASE_URL, store::INDEX);
                let list = get(&url, store::MAX_INDEX)
                    .and_then(|b| store::parse_index(&String::from_utf8_lossy(&b)));
                Box::new(move |app| {
                    app.store.catalog = list.map_or(Catalog::Failed, Catalog::Ready);
                })
            }
            Browse::StoreThumb(t) => {
                let tiles = get(&t.thumb_url(), store::MAX_THUMB)
                    .and_then(|b| image::decode_png(&b))
                    .and_then(|img| tile(&img));
                Box::new(move |app| app.thumb_ready(ThumbKey::Store(t.id), tiles))
            }
            Browse::InstalledThumb(t) => {
                let load = |p: &Option<String>| {
                    let bytes = std::fs::read(p.as_deref()?).ok()?;
                    image::decode_png(&bytes)
                };
                let images = [
                    load(&t.background_top),
                    load(&t.background_bottom),
                    load(&t.logo),
                ];
                let tiles = tile(&thumb::render(&t, images));
                Box::new(move |app| app.thumb_ready(ThumbKey::Installed(t.id), tiles))
            }
        };
        let _ = effects.send(effect);
    }
}

fn tile(img: &Rgba) -> Option<Tiles> {
    let ok = (img.width, img.height) == (thumb::WIDTH, thumb::HEIGHT);
    ok.then(|| image::tile_rgba8(img, thumb::TEX, thumb::TEX))
}
