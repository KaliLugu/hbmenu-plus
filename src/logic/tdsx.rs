//! En-tête 3DSX et analyse des services utilisés (port de `scanner.c`).

use std::io::{Read, Seek, SeekFrom};

pub const MAGIC: u32 = 0x5853_4433; // "3DSX"
/// Taille de l'en-tête de base (sans l'extension SMDH/RomFS).
pub const BASE_HEADER_SIZE: usize = 32;
/// Taille de l'en-tête étendu.
pub const EXT_HEADER_SIZE: usize = 44;

#[derive(Clone, Copy, Debug, Default)]
pub struct Header {
    pub magic: u32,
    pub header_size: u16,
    pub reloc_hdr_size: u16,
    pub format_ver: u32,
    pub flags: u32,
    pub code_seg_size: u32,
    pub rodata_seg_size: u32,
    pub data_seg_size: u32,
    pub bss_size: u32,
    pub smdh_offset: u32,
    pub smdh_size: u32,
    pub fs_offset: u32,
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}

impl Header {
    /// Décode les 32 premiers octets, et l'extension si `b` fait 44 octets.
    pub fn parse(b: &[u8]) -> Option<Self> {
        if b.len() < BASE_HEADER_SIZE {
            return None;
        }
        let mut h = Header {
            magic: u32_at(b, 0),
            header_size: u16_at(b, 4),
            reloc_hdr_size: u16_at(b, 6),
            format_ver: u32_at(b, 8),
            flags: u32_at(b, 12),
            code_seg_size: u32_at(b, 16),
            rodata_seg_size: u32_at(b, 20),
            data_seg_size: u32_at(b, 24),
            bss_size: u32_at(b, 28),
            ..Default::default()
        };
        if b.len() >= EXT_HEADER_SIZE {
            h.smdh_offset = u32_at(b, 32);
            h.smdh_size = u32_at(b, 36);
            h.fs_offset = u32_at(b, 40);
        }
        Some(h)
    }
}

/// Lit le SMDH intégré à un 3DSX (port de `menuEntryLoadEmbeddedSmdh`).
pub fn read_embedded_smdh<R: Read + Seek>(f: &mut R) -> Option<super::smdh::Smdh> {
    let mut hdr = [0u8; EXT_HEADER_SIZE];
    f.read_exact(&mut hdr).ok()?;
    let h = Header::parse(&hdr)?;
    if (h.header_size as usize) < EXT_HEADER_SIZE || (h.smdh_size as usize) < super::smdh::SMDH_SIZE
    {
        return None;
    }
    f.seek(SeekFrom::Start(h.smdh_offset.into())).ok()?;
    super::smdh::Smdh::read_from(f)
}

/// Services dont dépend le choix du processus cible sous *hax 2.x.
pub const SERVICES_THAT_MATTER: [&str; 5] = ["soc:U", "csnd:SND", "qtm:s", "nfc:u", "http:C"];
pub const NUM_SERVICES: usize = SERVICES_THAT_MATTER.len();

/// Métadonnées extraites d'un exécutable (`executableMetadata_s`).
#[derive(Clone, Copy, Debug, Default)]
pub struct ExecutableMetadata {
    pub scanned: bool,
    pub section_sizes: [u32; 3],
    /// Service utilisé (0/1), passé tel quel au bootloader *hax 2.x.
    pub services: [u8; NUM_SERVICES],
}

/// Lit les tailles de sections et, si `find_services`, cherche les noms de
/// services dans la section rodata. Port fidèle de `scan3dsx`.
pub fn scan<R: Read + Seek>(f: &mut R, find_services: bool) -> Option<ExecutableMetadata> {
    let mut hdr = [0u8; BASE_HEADER_SIZE];
    f.read_exact(&mut hdr).ok()?;
    let h = Header::parse(&hdr)?;
    if h.magic != MAGIC {
        return None;
    }
    let mut em = ExecutableMetadata {
        scanned: true,
        section_sizes: [
            h.code_seg_size,
            h.rodata_seg_size,
            h.data_seg_size + h.bss_size,
        ],
        services: [0; NUM_SERVICES],
    };
    if !find_services {
        return Some(em);
    }

    const BUF: usize = 0x1000;
    const MAXPAT: usize = 0x10;
    let mut buffer = [0u8; BUF + MAXPAT];
    let patterns: Vec<&[u8]> = SERVICES_THAT_MATTER.iter().map(|s| s.as_bytes()).collect();
    let mut found = [false; NUM_SERVICES];

    let skip =
        u64::from(h.header_size) + 3 * u64::from(h.reloc_hdr_size) + u64::from(h.code_seg_size);
    f.seek(SeekFrom::Start(skip)).ok()?;

    let mut total = 0usize;
    loop {
        let elements = read_up_to(f, &mut buffer[MAXPAT..]);
        let mut counts = [0usize; NUM_SERVICES];
        for &v in &buffer[..elements + MAXPAT] {
            for (j, pat) in patterns.iter().enumerate() {
                if found[j] {
                    continue;
                }
                if pat.get(counts[j]) == Some(&v) {
                    counts[j] += 1;
                } else if pat[0] == v {
                    counts[j] = 1;
                } else {
                    counts[j] = 0;
                }
                if counts[j] == pat.len() {
                    found[j] = true;
                }
            }
        }
        buffer.copy_within(BUF..BUF + MAXPAT, 0);
        total += elements;
        if !(elements == BUF && total < h.rodata_seg_size as usize) {
            break;
        }
    }
    for (s, f) in em.services.iter_mut().zip(found) {
        *s = f as u8;
    }
    Some(em)
}

fn read_up_to(f: &mut impl Read, buf: &mut [u8]) -> usize {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    n
}

#[cfg(test)]
pub(crate) fn sample_3dsx(rodata: &[u8], smdh: Option<&[u8]>) -> Vec<u8> {
    let mut v = vec![0u8; EXT_HEADER_SIZE];
    v[..4].copy_from_slice(&MAGIC.to_le_bytes());
    v[4..6].copy_from_slice(&(EXT_HEADER_SIZE as u16).to_le_bytes());
    v[16..20].copy_from_slice(&0u32.to_le_bytes());
    v[20..24].copy_from_slice(&(rodata.len() as u32).to_le_bytes());
    v.extend_from_slice(rodata);
    if let Some(s) = smdh {
        let off = v.len() as u32;
        v[32..36].copy_from_slice(&off.to_le_bytes());
        v[36..40].copy_from_slice(&(s.len() as u32).to_le_bytes());
        v.extend_from_slice(s);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn finds_services() {
        let exe = sample_3dsx(b"\0\0soc:U\0junk\0http:C\0", None);
        let em = scan(&mut Cursor::new(&exe), true).unwrap();
        assert_eq!(em.services, [1, 0, 0, 0, 1]);
        assert_eq!(em.section_sizes[1], 20);
    }

    #[test]
    fn embedded_smdh() {
        let smdh = crate::logic::smdh::sample("App", "Desc", "Me");
        let exe = sample_3dsx(b"rodata", Some(&smdh));
        let s = read_embedded_smdh(&mut Cursor::new(&exe)).unwrap();
        assert_eq!(s.short_description(1), "App");
    }

    #[test]
    fn rejects_bad_magic() {
        assert!(scan(&mut Cursor::new(vec![0u8; 64]), true).is_none());
    }
}
