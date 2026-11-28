//! Format SMDH (métadonnées + icônes d'une application 3DS).

pub const SMDH_SIZE: usize = 0x36C0;
const TITLES_OFFSET: usize = 0x8;
const TITLE_SIZE: usize = 0x200;
const BIG_ICON_OFFSET: usize = 0x24C0;
/// Icône 48×48 RGB565, déjà en ordre « tuilé » GPU.
pub const BIG_ICON_PIXELS: usize = 48 * 48;

#[derive(Clone)]
pub struct Smdh {
    data: Box<[u8; SMDH_SIZE]>,
}

impl std::fmt::Debug for Smdh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Smdh")
            .field("title", &self.short_description(1))
            .finish()
    }
}

fn utf16_field(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

impl Smdh {
    /// Construit depuis un tampon d'au moins `SMDH_SIZE` octets.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.get(..SMDH_SIZE)?;
        let mut data = Box::new([0u8; SMDH_SIZE]);
        data.copy_from_slice(bytes);
        Some(Self { data })
    }

    pub fn read_from(r: &mut impl std::io::Read) -> Option<Self> {
        let mut data = Box::new([0u8; SMDH_SIZE]);
        r.read_exact(&mut data[..]).ok()?;
        Some(Self { data })
    }

    fn title(&self, lang: usize) -> &[u8] {
        let lang = lang.min(15);
        let off = TITLES_OFFSET + lang * TITLE_SIZE;
        &self.data[off..off + TITLE_SIZE]
    }

    pub fn short_description(&self, lang: usize) -> String {
        utf16_field(&self.title(lang)[..0x80])
    }

    pub fn long_description(&self, lang: usize) -> String {
        utf16_field(&self.title(lang)[0x80..0x180])
    }

    pub fn publisher(&self, lang: usize) -> String {
        utf16_field(&self.title(lang)[0x180..0x200])
    }

    /// Pixels de la grande icône (48×48 RGB565, ordre tuilé).
    pub fn big_icon(&self) -> Vec<u16> {
        self.data[BIG_ICON_OFFSET..BIG_ICON_OFFSET + BIG_ICON_PIXELS * 2]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect()
    }
}

/// Certaines applis indiquent un retour à la ligne par deux espaces
/// (port de `fixSpaceNewLine`).
pub fn fix_space_newline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = '\0';
    for c in s.chars() {
        if c == ' ' && last == ' ' {
            out.pop();
            out.push('\n');
        } else {
            out.push(c);
        }
        last = c;
    }
    out
}

#[cfg(test)]
pub(crate) fn sample(name: &str, desc: &str, author: &str) -> Vec<u8> {
    let mut v = vec![0u8; SMDH_SIZE];
    v[..4].copy_from_slice(b"SMDH");
    for lang in 0..16 {
        let off = TITLES_OFFSET + lang * TITLE_SIZE;
        for (field, s) in [(0usize, name), (0x80, desc), (0x180, author)] {
            for (i, u) in s.encode_utf16().enumerate() {
                v[off + field + i * 2..off + field + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
            }
        }
    }
    v[BIG_ICON_OFFSET..BIG_ICON_OFFSET + 2].copy_from_slice(&0xF800u16.to_le_bytes());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_titles() {
        let s = Smdh::from_bytes(&sample("ftpd", "FTP Server", "mtheall")).unwrap();
        assert_eq!(s.short_description(1), "ftpd");
        assert_eq!(s.long_description(2), "FTP Server");
        assert_eq!(s.publisher(1), "mtheall");
        assert_eq!(s.big_icon()[0], 0xF800);
        assert_eq!(s.big_icon().len(), 48 * 48);
    }

    #[test]
    fn newline_fix() {
        assert_eq!(fix_space_newline("ab  cd"), "ab\ncd");
        assert_eq!(fix_space_newline("a   b"), "a\nb");
        assert_eq!(fix_space_newline("a b"), "a b");
    }
}
