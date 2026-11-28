//! Titres installés (port de `titles.c`).

use ctru_sys as sys;

use super::sys::{failed, succeeded};
use crate::logic::smdh::{Smdh, SMDH_SIZE};

#[derive(Default)]
struct TitleList {
    total: u32,
    ids: Vec<u64>,
}

/// Listes par support : 0 = NAND, 1 = SD, 2 = cartouche.
#[derive(Default)]
pub struct Titles {
    lists: [TitleList; 3],
}

impl Titles {
    /// Nombre de titres, cartouche d'abord, puis SD, puis NAND.
    pub fn count(&self) -> usize {
        self.lists.iter().map(|l| l.ids.len()).sum()
    }

    pub fn get(&self, index: usize) -> Option<(u64, u8)> {
        let mut i = index;
        for media in [2u8, 1, 0] {
            let l = &self.lists[media as usize];
            if i < l.ids.len() {
                return Some((l.ids[i], media));
            }
            i -= l.ids.len();
        }
        None
    }

    pub fn exists(&self, tid: u64, media: u8) -> bool {
        self.lists
            .get(media as usize)
            .is_some_and(|l| l.ids.contains(&tid))
    }

    /// Relit le nombre de titres par support ; `true` si une mise à jour est nécessaire.
    pub fn refresh_counts(&mut self) -> bool {
        let mut need = false;
        for (i, l) in self.lists.iter_mut().enumerate() {
            let mut n: u32 = 0;
            let r = unsafe { sys::AM_GetTitleCount(i as _, &mut n) };
            if failed(r) && l.total != 0 {
                need = true;
                l.total = 0;
            } else if succeeded(r) && l.total != n {
                need = true;
                l.total = n;
            }
        }
        need
    }

    /// Recharge les identifiants (applications, démos, DLC… filtrés comme en C).
    pub fn update(&mut self) {
        for (i, l) in self.lists.iter_mut().enumerate() {
            l.ids.clear();
            if l.total == 0 {
                continue;
            }
            let mut ids = vec![0u64; l.total as usize];
            let mut read: u32 = 0;
            let r = unsafe { sys::AM_GetTitleList(&mut read, i as _, l.total, ids.as_mut_ptr()) };
            if failed(r) {
                l.total = 0;
                continue;
            }
            ids.truncate(read as usize);
            l.ids = ids
                .into_iter()
                .filter(|tid| matches!((tid >> 32) as u32, 0x0004_0010 | 0x0004_0000 | 0x0004_0002))
                .collect();
        }
    }

    /// Synchrone : met à jour si le nombre de titres a changé.
    pub fn check_update(&mut self) -> bool {
        let need = self.refresh_counts();
        if need {
            self.update();
        }
        need
    }
}

fn open_icon(tid: u64, media: u8) -> Option<sys::Handle> {
    let file_path: [u32; 5] = [0, 0, 2, 0x6E6F_6369, 0];
    let archive_path: [u32; 4] = [tid as u32, (tid >> 32) as u32, media as u32, 0];
    let apath = sys::FS_Path {
        type_: sys::PATH_BINARY,
        size: core::mem::size_of_val(&archive_path) as u32,
        data: archive_path.as_ptr().cast(),
    };
    let fpath = sys::FS_Path {
        type_: sys::PATH_BINARY,
        size: core::mem::size_of_val(&file_path) as u32,
        data: file_path.as_ptr().cast(),
    };
    let mut h: sys::Handle = 0;
    let r = unsafe {
        sys::FSUSER_OpenFileDirectly(
            &mut h,
            sys::ARCHIVE_SAVEDATA_AND_CONTENT,
            apath,
            fpath,
            sys::FS_OPEN_READ as u32,
            0,
        )
    };
    succeeded(r).then_some(h)
}

/// Un titre (ou une cartouche si `tid == 0`, `media == 2`) est-il lisible ?
pub fn title_present(tid: u64, media: u8) -> bool {
    match open_icon(tid, media) {
        Some(h) => {
            unsafe {
                let _ = sys::FSFILE_Close(h);
            }
            true
        }
        None => false,
    }
}

/// Lit le SMDH d'un titre installé.
pub fn load_smdh(tid: u64, media: u8) -> Option<Smdh> {
    let h = open_icon(tid, media)?;
    let mut buf = vec![0u8; SMDH_SIZE];
    let mut read: u32 = 0;
    let r = unsafe { sys::FSFILE_Read(h, &mut read, 0, buf.as_mut_ptr().cast(), SMDH_SIZE as u32) };
    unsafe {
        let _ = sys::FSFILE_Close(h);
    }
    (succeeded(r) && read as usize == SMDH_SIZE)
        .then(|| Smdh::from_bytes(&buf))
        .flatten()
}
