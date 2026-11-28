//! Lancement des homebrews (port de `launch.c`, `loaders/rosalina.c`,
//! `loaders/hax2.c`).

use core::ptr::addr_of_mut;
use std::ffi::CString;
use std::sync::Mutex;

use ctru_sys as sys;

use super::sys::{__system_retAddr, open_sdmc_file, succeeded};
use super::titles;
use super::worker::Ctx;
use crate::logic::args::{ArgData, ARG_BUF_SIZE};
use crate::logic::cfmt;
use crate::logic::lang::{self, StrId};
use crate::logic::memmap;
use crate::logic::menu::MenuEntry;
use crate::logic::tdsx::{ExecutableMetadata, NUM_SERVICES};

pub const SHOW_REBOOT: u32 = 1 << 0;
pub const NEED_SCAN: u32 = 1 << 1;

enum Kind {
    /// Luma3DS : le service `hb:ldr` lance le 3DSX après la sortie du menu.
    Rosalina { hbldr: sys::Handle },
    /// *hax 2.x (obsolète) : saut vers le bootloader à la sortie.
    Hax2(Mutex<Hax2>),
}

pub struct Loader {
    pub name: &'static str,
    pub flags: u32,
    kind: Kind,
}

#[derive(Default)]
struct Hax2 {
    target_process: i32,
}

impl Loader {
    /// Choisit le premier loader disponible (Rosalina, puis *hax 2.x).
    pub fn init() -> Loader {
        let mut h: sys::Handle = 0;
        if succeeded(unsafe { sys::svcConnectToPort(&mut h, c"hb:ldr".as_ptr()) }) {
            return Loader {
                name: "Rosalina",
                flags: 0,
                kind: Kind::Rosalina { hbldr: h },
            };
        }
        if succeeded(unsafe { sys::amInit() }) {
            return Loader {
                name: "hax 2.x",
                flags: SHOW_REBOOT | NEED_SCAN,
                kind: Kind::Hax2(Mutex::new(Hax2 { target_process: -1 })),
            };
        }
        super::sys::panic_break();
    }

    pub fn deinit(&self) {
        match &self.kind {
            Kind::Rosalina { hbldr } => unsafe {
                let _ = sys::svcCloseHandle(*hbldr);
            },
            Kind::Hax2(_) => unsafe { sys::amExit() },
        }
    }

    pub fn has_flag(&self, f: u32) -> bool {
        self.flags & f != 0
    }

    pub fn can_use_titles(&self) -> bool {
        matches!(self.kind, Kind::Hax2(_))
    }

    fn use_title(&self, tid: u64, media: u8) {
        let Kind::Hax2(state) = &self.kind else {
            return;
        };
        state.lock().unwrap().target_process = -2;
        unsafe {
            let g = &mut *addr_of_mut!(HAX2);
            g.tid = tid;
            g.media = media;
            let path = format!(
                "sdmc:/mmap/{:08X}{:08X}.xml",
                (tid >> 32) as u32,
                tid as u32
            );
            if let Some(map) = memmap::load(&path) {
                let words = map.to_words();
                if words.len() <= g.memmap.len() {
                    g.memmap[..words.len()].copy_from_slice(&words);
                    g.use_memmap = true;
                }
            }
        }
    }

    /// Lance le fichier. `Err` = message d'erreur (titre, texte) à afficher.
    fn launch_file(
        &self,
        lang: usize,
        path: &str,
        args: &ArgData,
        em: &ExecutableMetadata,
    ) -> Result<(), (String, String)> {
        match &self.kind {
            Kind::Rosalina { hbldr } => {
                let p = path.strip_prefix("sdmc:").unwrap_or(path);
                unsafe {
                    hbldr_set_target(*hbldr, p);
                    hbldr_set_argv(*hbldr, args.raw());
                }
                Ok(())
            }
            Kind::Hax2(state) => {
                let mut st = state.lock().unwrap();
                if em.scanned && st.target_process == -1 {
                    st.target_process = unsafe { best_process(em) };
                } else if st.target_process != -1 {
                    st.target_process = -2;
                }
                let g = unsafe { &mut *addr_of_mut!(HAX2) };
                g.target_process = st.target_process;
                if st.target_process == -1 {
                    match open_sdmc_file(path) {
                        Some(h) => g.file = h,
                        None => {
                            return Err((
                                lang::get(lang, StrId::IOError).to_string(),
                                cfmt::format(
                                    lang::get(lang, StrId::CouldNotOpenFile),
                                    &[path.into()],
                                ),
                            ))
                        }
                    }
                }
                let used = args.used_len().min(ARG_BUF_SIZE);
                let raw = args.raw();
                for (i, w) in g.argbuf.iter_mut().enumerate() {
                    let o = i * 4;
                    *w = u32::from_le_bytes(raw[o..o + 4].try_into().unwrap());
                }
                g.arglen = used as u32;
                unsafe { __system_retAddr = Some(bootloader_jump) };
                Ok(())
            }
        }
    }
}

// --- Rosalina (hb:ldr) ------------------------------------------------------

fn ipc_header(cmd: u32, normal: u32, translate: u32) -> u32 {
    (cmd << 16) | ((normal & 0x3F) << 6) | (translate & 0x3F)
}

fn ipc_static_buffer(size: usize, id: u32) -> u32 {
    ((size as u32) << 14) | ((id & 0xF) << 10) | 0x2
}

unsafe fn hbldr_set_target(h: sys::Handle, path: &str) -> sys::Result {
    let Ok(c) = CString::new(path) else { return -1 };
    let bytes = c.as_bytes_with_nul();
    let cmd = sys::getThreadCommandBuffer();
    *cmd = ipc_header(2, 0, 2);
    *cmd.add(1) = ipc_static_buffer(bytes.len(), 0);
    *cmd.add(2) = bytes.as_ptr() as u32;
    let mut rc = sys::svcSendSyncRequest(h);
    if succeeded(rc) {
        rc = *cmd.add(1) as sys::Result;
    }
    rc
}

unsafe fn hbldr_set_argv(h: sys::Handle, buf: &[u8; ARG_BUF_SIZE]) -> sys::Result {
    let cmd = sys::getThreadCommandBuffer();
    *cmd = ipc_header(3, 0, 2);
    *cmd.add(1) = ipc_static_buffer(buf.len(), 1);
    *cmd.add(2) = buf.as_ptr() as u32;
    let mut rc = sys::svcSendSyncRequest(h);
    if succeeded(rc) {
        rc = *cmd.add(1) as sys::Result;
    }
    rc
}

// --- *hax 2.x ------------------------------------------------------------------

/// État lu par `bootloader_jump`, appelé par libctru après la fin de `main`.
struct Hax2Globals {
    target_process: i32,
    tid: u64,
    media: u8,
    file: sys::Handle,
    argbuf: [u32; ARG_BUF_SIZE / 4],
    arglen: u32,
    memmap: [u32; 0x40],
    use_memmap: bool,
}

static mut HAX2: Hax2Globals = Hax2Globals {
    target_process: -1,
    tid: 0,
    media: 0,
    file: 0,
    argbuf: [0; ARG_BUF_SIZE / 4],
    arglen: 0,
    memmap: [0; 0x40],
    use_memmap: false,
};

#[repr(C)]
struct ProcessEntry {
    process_id: i32,
    capabilities: [bool; 0x10],
}

type CallBootloader = unsafe extern "C" fn(sys::Handle, *mut u32, u32);
type CallBootloaderNewProcess = unsafe extern "C" fn(i32, *mut u32, u32);
type CallBootloaderRunTitle = unsafe extern "C" fn(u8, *mut u32, u32, u32, u32);
type CallBootloaderRunTitleCustom = unsafe extern "C" fn(u8, *mut u32, u32, u32, u32, *mut u32);
type GetBestProcess =
    unsafe extern "C" fn(*mut u32, *mut bool, i32, *mut ProcessEntry, i32, *mut i32);

unsafe fn best_process(em: &ExecutableMetadata) -> i32 {
    let get_best: GetBestProcess = core::mem::transmute(0x0010_000Cusize);
    let mut sizes = em.section_sizes;
    let mut req: [bool; NUM_SERVICES] = em.services.map(|s| s != 0);
    let mut out: [ProcessEntry; 4] = core::array::from_fn(|_| ProcessEntry {
        process_id: 0,
        capabilities: [false; 0x10],
    });
    let mut out_len = 0i32;
    get_best(
        sizes.as_mut_ptr(),
        req.as_mut_ptr(),
        NUM_SERVICES as i32,
        out.as_mut_ptr(),
        4,
        &mut out_len,
    );

    // Tous les services voulus sont-ils disponibles dans le premier candidat ?
    if (0..NUM_SERVICES).all(|j| req[j] <= out[0].capabilities[j]) {
        return out[0].process_id;
    }
    // Sinon : le candidat qui couvre le plus de services prioritaires
    let mut best = 0usize;
    let mut best_sum = 0;
    for (i, o) in out.iter().enumerate().take(out_len.clamp(0, 4) as usize) {
        let sum = (0..NUM_SERVICES)
            .filter(|&j| em.services[j] == 1 && o.capabilities[j])
            .count();
        if sum > best_sum {
            best = i;
            best_sum = sum;
        }
    }
    out[best].process_id
}

unsafe extern "C" fn bootloader_jump() {
    let g = &mut *addr_of_mut!(HAX2);
    let argbuf = g.argbuf.as_mut_ptr();
    match g.target_process {
        -1 => {
            let f: CallBootloader = core::mem::transmute(0x0010_0000usize);
            f(g.file, argbuf, g.arglen);
        }
        -2 => {
            let (lo, hi) = (g.tid as u32, (g.tid >> 32) as u32);
            if g.use_memmap {
                let f: CallBootloaderRunTitleCustom = core::mem::transmute(0x0010_0014usize);
                f(g.media, argbuf, g.arglen, lo, hi, g.memmap.as_mut_ptr());
            } else {
                let f: CallBootloaderRunTitle = core::mem::transmute(0x0010_0010usize);
                f(g.media, argbuf, g.arglen, lo, hi);
            }
        }
        pid => {
            let f: CallBootloaderNewProcess = core::mem::transmute(0x0010_0008usize);
            f(pid, argbuf, g.arglen);
        }
    }
}

// --- HOME --------------------------------------------------------------------

/// Événement `hb:kill` fourni par certains points d'entrée pour revenir au menu HOME.
pub fn hb_kill_handle() -> sys::Handle {
    unsafe { sys::envGetHandle(c"hb:kill".as_ptr()) }
}

/// Retour au menu HOME (port de `launchHomeMenu`) ; renvoie `false` si indisponible.
pub fn launch_home_menu(hb_kill: sys::Handle) -> bool {
    if hb_kill == 0 {
        return false;
    }
    unsafe {
        let _ = sys::svcSignalEvent(hb_kill);
        __system_retAddr = None;
    }
    true
}

// --- Entrée de menu ------------------------------------------------------------

/// Port de `launchMenuEntry` (exécuté sur le worker).
pub fn launch_menu_entry(ctx: &Ctx, mut me: MenuEntry) {
    let sh = &ctx.shared;
    let loader = &sh.loader;
    let lang = sh.lang;
    let error = |msg: String| {
        let title = loader.name.to_string();
        ctx.post(move |app| app.error_screen(title, msg));
    };

    let can_use_titles = loader.can_use_titles();
    if !me.descriptor.target_titles.is_empty() && can_use_titles {
        let found = {
            let mut t = sh.titles.lock().unwrap();
            t.check_update();
            me.descriptor
                .target_titles
                .iter()
                .copied()
                .find(|tt| t.exists(tt.tid, tt.mediatype))
        };
        let Some(tt) = found else {
            return error(lang::get(lang, StrId::MissingTargetTitle).to_string());
        };
        loader.use_title(tt.tid, tt.mediatype);
    } else if me.descriptor.select_target_process {
        if !can_use_titles {
            return error(lang::get(lang, StrId::NoTargetTitleSupport).to_string());
        }
        let Some(tt) = me.selected_title else {
            ctx.post(move |app| app.title_select_init(me));
            return;
        };
        loader.use_title(tt.tid, tt.mediatype);
    }

    if loader.has_flag(NEED_SCAN) {
        let p = me.path.clone();
        me.descriptor.scan_file(&p);
    }

    match loader.launch_file(lang, &me.path, &me.args, &me.descriptor.executable_metadata) {
        Ok(()) => ctx.post(|app| app.ui.exit_loop()),
        Err((title, msg)) => ctx.post(move |app| app.error_screen(title, msg)),
    }
}

/// Une cartouche est-elle insérée (pour l'option « redémarrer sur la cartouche ») ?
pub fn gamecard_present() -> bool {
    titles::title_present(0, 2)
}
