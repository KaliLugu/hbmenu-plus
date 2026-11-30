//! Accès bas niveau à libctru : symboles non exposés par `ctru-sys`,
//! constantes, helpers, et système de fichiers SD avec attributs.

use core::ffi::{c_char, c_int, c_long, c_void};
use std::io;

use crate::logic::menu::{DirEnt, Fs, StdFs};

/// Pointeur C partageable entre threads (valeur constante).
#[repr(transparent)]
pub struct SyncPtr(pub *const c_char);
unsafe impl Sync for SyncPtr {}

/// RomFS de secours quand le launcher est démarré sans argv
/// (`boot.3dsx` lancé par Rosalina), comme `__romfs_path` en C.
#[no_mangle]
#[used]
pub static __romfs_path: SyncPtr = SyncPtr(c"sdmc:/boot.3dsx".as_ptr());

extern "C" {
    /// Adresse de retour appelée par libctru à la sortie (loader *hax 2.x).
    pub static mut __system_retAddr: Option<unsafe extern "C" fn()>;
    /// IP locale en ordre réseau (bloquée dans les bindings `ctru-sys`).
    pub fn gethostid() -> c_long;
    /// argv reçu du loader (`argv[0]` : chemin du `.3dsx`).
    pub static __system_argc: c_int;
    pub static __system_argv: *mut *mut c_char;
}

pub fn failed(r: ctru_sys::Result) -> bool {
    r < 0
}

pub fn succeeded(r: ctru_sys::Result) -> bool {
    r >= 0
}

/// Équivalent de `svcBreak(USERBREAK_PANIC)`.
pub fn panic_break() -> ! {
    unsafe { ctru_sys::svcBreak(ctru_sys::USERBREAK_PANIC) };
    #[allow(clippy::empty_loop)]
    loop {}
}

pub mod keys {
    pub const A: u32 = ctru_sys::KEY_A;
    pub const B: u32 = ctru_sys::KEY_B;
    pub const X: u32 = ctru_sys::KEY_X;
    pub const Y: u32 = ctru_sys::KEY_Y;
    pub const L: u32 = ctru_sys::KEY_L;
    pub const R: u32 = ctru_sys::KEY_R;
    pub const START: u32 = ctru_sys::KEY_START;
    pub const SELECT: u32 = ctru_sys::KEY_SELECT;
    pub const TOUCH: u32 = ctru_sys::KEY_TOUCH;
    pub const UP: u32 = ctru_sys::KEY_UP;
    pub const DOWN: u32 = ctru_sys::KEY_DOWN;
    pub const LEFT: u32 = ctru_sys::KEY_LEFT;
    pub const RIGHT: u32 = ctru_sys::KEY_RIGHT;
}

/// Chemin UTF-16 terminé par NUL.
pub fn utf16_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `sdmc:/x` → `/x` ; `/x` reste tel quel ; autre périphérique → `None`.
pub fn sdmc_relative(path: &str) -> Option<&str> {
    match path.strip_prefix("sdmc:") {
        Some(p) => Some(if p.is_empty() { "/" } else { p }),
        None if path.starts_with('/') => Some(path),
        None => None,
    }
}

pub fn empty_path() -> ctru_sys::FS_Path {
    ctru_sys::FS_Path {
        type_: ctru_sys::PATH_EMPTY,
        size: 1,
        data: c"".as_ptr().cast(),
    }
}

/// Ouvre un fichier de la SD directement via FS (port de `launchOpenFile`).
pub fn open_sdmc_file(path: &str) -> Option<ctru_sys::Handle> {
    let rel = sdmc_relative(path)?;
    let w = utf16_nul(rel);
    let fpath = ctru_sys::FS_Path {
        type_: ctru_sys::PATH_UTF16,
        size: (w.len() * 2) as u32,
        data: w.as_ptr().cast(),
    };
    let mut h: ctru_sys::Handle = 0;
    let r = unsafe {
        ctru_sys::FSUSER_OpenFileDirectly(
            &mut h,
            ctru_sys::ARCHIVE_SDMC,
            empty_path(),
            fpath,
            ctru_sys::FS_OPEN_READ as u32,
            0,
        )
    };
    succeeded(r).then_some(h)
}

/// Système de fichiers de la carte SD, avec l'attribut « caché ».
pub struct SdmcFs;

impl Fs for SdmcFs {
    fn list_dir(&self, path: &str) -> io::Result<Vec<DirEnt>> {
        let Some(rel) = sdmc_relative(path) else {
            return StdFs.list_dir(path);
        };
        let w = utf16_nul(rel);
        unsafe {
            let mut arch: ctru_sys::FS_Archive = 0;
            if failed(ctru_sys::FSUSER_OpenArchive(
                &mut arch,
                ctru_sys::ARCHIVE_SDMC,
                empty_path(),
            )) {
                return StdFs.list_dir(path);
            }
            let dpath = ctru_sys::FS_Path {
                type_: ctru_sys::PATH_UTF16,
                size: (w.len() * 2) as u32,
                data: w.as_ptr().cast(),
            };
            let mut h: ctru_sys::Handle = 0;
            if failed(ctru_sys::FSUSER_OpenDirectory(&mut h, arch, dpath)) {
                let _ = ctru_sys::FSUSER_CloseArchive(arch);
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            const BATCH: usize = 16;
            let mut buf: Vec<ctru_sys::FS_DirectoryEntry> =
                (0..BATCH).map(|_| core::mem::zeroed()).collect();
            let mut out = Vec::new();
            loop {
                let mut n: u32 = 0;
                let r = ctru_sys::FSDIR_Read(h, &mut n, BATCH as u32, buf.as_mut_ptr());
                if failed(r) || n == 0 {
                    break;
                }
                for e in &buf[..n as usize] {
                    let len = e.name.iter().position(|&c| c == 0).unwrap_or(e.name.len());
                    out.push(DirEnt {
                        name: String::from_utf16_lossy(&e.name[..len]),
                        is_dir: e.attributes & ctru_sys::FS_ATTRIBUTE_DIRECTORY != 0,
                        hidden: e.attributes & ctru_sys::FS_ATTRIBUTE_HIDDEN != 0,
                    });
                }
            }
            let _ = ctru_sys::FSDIR_Close(h);
            let _ = ctru_sys::FSUSER_CloseArchive(arch);
            Ok(out)
        }
    }
}

/// Libère un bloc alloué par la libc (structures Tex3DS).
///
/// # Safety
/// `p` doit venir de `malloc` et ne plus être utilisé ensuite.
pub unsafe fn c_free(p: *mut c_void) {
    libc::free(p);
}
