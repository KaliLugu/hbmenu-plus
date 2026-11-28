//! Tampon d'arguments passé au homebrew lancé (port de `argData_s`).
//!
//! Format : `u32` little-endian = argc, puis les arguments terminés par `\0`,
//! le tout dans 0x400 octets.

pub const ARG_BUF_SIZE: usize = 0x400;

#[derive(Clone)]
pub struct ArgData {
    buf: [u8; ARG_BUF_SIZE],
    pos: usize,
}

impl Default for ArgData {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for ArgData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.args()).finish()
    }
}

impl ArgData {
    pub fn new() -> Self {
        Self {
            buf: [0; ARG_BUF_SIZE],
            pos: 4,
        }
    }

    pub fn argc(&self) -> u32 {
        u32::from_le_bytes(self.buf[..4].try_into().unwrap())
    }

    /// Ajoute un argument. Renvoie sa longueur NUL comprise, comme `launchAddArg`
    /// (y compris quand il ne rentre pas et est ignoré).
    pub fn add(&mut self, arg: &[u8]) -> usize {
        let arg = arg.split(|&b| b == 0).next().unwrap_or(&[]);
        let len = arg.len() + 1;
        if self.pos + len >= ARG_BUF_SIZE {
            return len;
        }
        self.buf[self.pos..self.pos + arg.len()].copy_from_slice(arg);
        self.buf[self.pos + arg.len()] = 0;
        self.pos += len;
        let argc = self.argc() + 1;
        self.buf[..4].copy_from_slice(&argc.to_le_bytes());
        len
    }

    pub fn add_str(&mut self, arg: &str) -> usize {
        self.add(arg.as_bytes())
    }

    /// Découpe une ligne de commande (espaces/tabulations, guillemets simples ou
    /// doubles), port fidèle de `launchAddArgsFromString`.
    pub fn add_from_string(&mut self, arg: &str) {
        let mut s: Vec<u8> = arg.as_bytes().to_vec();
        let endarg = s.len();
        if endarg == 0 {
            return;
        }
        s.extend_from_slice(&[0, 0]);
        let mut p = 0usize;
        loop {
            let mut c;
            loop {
                c = s[p];
                p += 1;
                if !((c == b' ' || c == b'\t') && p < endarg) {
                    break;
                }
            }
            let mut start = p - 1;
            if c == b'"' || c == b'\'' {
                let quote = c;
                start += 1;
                loop {
                    let ch = s[p];
                    p += 1;
                    if !(ch != quote && p < endarg) {
                        break;
                    }
                }
            } else {
                loop {
                    c = s[p];
                    p += 1;
                    if !(c != b' ' && c != b'\t' && p < endarg) {
                        break;
                    }
                }
            }
            p -= 1;
            if p == endarg - 1 {
                if s[p] == b'"' || s[p] == b'\'' {
                    s[p] = 0;
                }
                p += 1;
            } else {
                s[p] = 0;
                p += 1;
            }
            self.add(&s[start..]);
            if p >= endarg {
                break;
            }
        }
    }

    /// Ajoute une suite d'arguments séparés par `\0` (tampon reçu de 3dslink).
    pub fn add_nul_separated(&mut self, data: &[u8]) {
        let mut i = 0;
        while i < data.len() {
            i += self.add(&data[i..]);
        }
    }

    /// Tampon complet (0x400 octets), envoyé tel quel à Rosalina.
    pub fn raw(&self) -> &[u8; ARG_BUF_SIZE] {
        &self.buf
    }

    /// Longueur utile (`dst - buf` en C), utilisée par le loader *hax 2.x.
    pub fn used_len(&self) -> usize {
        self.pos
    }

    /// Arguments sous forme de chaînes (debug et tests).
    pub fn args(&self) -> Vec<String> {
        self.buf[4..self.pos]
            .split(|&b| b == 0)
            .take(self.argc() as usize)
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Vec<String> {
        let mut a = ArgData::new();
        a.add_from_string(s);
        a.args()
    }

    #[test]
    fn split_command_line() {
        assert_eq!(parse("a b c"), ["a", "b", "c"]);
        assert_eq!(parse("\"hello world\" x"), ["hello world", "x"]);
        assert_eq!(parse("x 'y z'"), ["x", "y z"]);
        assert_eq!(parse("x \"y\""), ["x", "y"]);
        assert_eq!(parse("  lead\tTab"), ["lead", "Tab"]);
    }

    #[test]
    fn overflow_is_ignored() {
        let mut a = ArgData::new();
        let big = "x".repeat(0x3F0);
        a.add_str(&big);
        assert_eq!(a.add_str("yyyyyyyyyyyyyyyyyyyy"), 21);
        assert_eq!(a.argc(), 1);
    }

    #[test]
    fn nul_separated() {
        let mut a = ArgData::new();
        a.add_nul_separated(b"3dslink:/app.3dsx\0-v\0");
        assert_eq!(a.args(), ["3dslink:/app.3dsx", "-v"]);
    }
}
