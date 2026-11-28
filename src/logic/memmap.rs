//! Cartes mémoire `/mmap/<tid>.xml` pour le loader *hax 2.x (port de `memmap.cpp`).

use super::xml::{self, Element};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub num: u32,
    pub text_end: u32,
    pub data_address: u32,
    pub data_size: u32,
    pub process_linear_offset: u32,
    pub process_hook_address: u32,
    pub process_app_code_address: u32,
    pub process_hook_tid_low: u32,
    pub process_hook_tid_high: u32,
    pub mediatype: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub src: u32,
    pub dst: u32,
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemMap {
    pub header: Header,
    pub map: Vec<Entry>,
}

/// `strtoul(s, NULL, 0)` : décimal, `0x` hexadécimal ou `0` octal.
fn parse_c_uint(s: &str) -> u32 {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (radix, digits) = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        (16, h)
    } else if s.len() > 1 && s.starts_with('0') {
        (8, &s[1..])
    } else {
        (10, s)
    };
    let digits: String = digits.chars().take_while(|c| c.is_digit(radix)).collect();
    let v = u64::from_str_radix(&digits, radix).unwrap_or(0) as u32;
    if neg {
        v.wrapping_neg()
    } else {
        v
    }
}

fn get(el: &Element, name: &str) -> u32 {
    el.child_text(name).map_or(0, parse_c_uint)
}

pub fn parse(src: &str) -> Option<MemMap> {
    let doc = xml::parse(src)?;
    let h = doc.child("header")?;
    let header = Header {
        num: get(h, "num"),
        text_end: get(h, "text_end"),
        data_address: get(h, "data_address"),
        data_size: get(h, "data_size"),
        process_linear_offset: get(h, "processLinearOffset"),
        process_hook_address: get(h, "processHookAddress"),
        process_app_code_address: get(h, "processAppCodeAddress"),
        process_hook_tid_low: get(h, "processHookTidLow"),
        process_hook_tid_high: get(h, "processHookTidHigh"),
        mediatype: get(h, "mediatype"),
    };
    let map: Vec<Entry> = doc
        .child("map")?
        .children_named("entry")
        .take(header.num as usize)
        .map(|e| Entry {
            src: get(e, "src"),
            dst: get(e, "dst"),
            size: get(e, "size"),
        })
        .collect();
    (map.len() == header.num as usize).then_some(MemMap { header, map })
}

pub fn load(path: &str) -> Option<MemMap> {
    let bytes = std::fs::read(path).ok()?;
    parse(&String::from_utf8_lossy(&bytes))
}

impl MemMap {
    /// Sérialise au format binaire `memmap_t` attendu par le bootloader
    /// (en-tête de 10 `u32` + 16 `bool`, puis les entrées).
    pub fn to_words(&self) -> Vec<u32> {
        let h = &self.header;
        let mut w = vec![
            h.num,
            h.text_end,
            h.data_address,
            h.data_size,
            h.process_linear_offset,
            h.process_hook_address,
            h.process_app_code_address,
            h.process_hook_tid_low,
            h.process_hook_tid_high,
            h.mediatype,
        ];
        w.extend([0u32; 4]); // capabilities[0x10]
        for e in &self.map {
            w.extend([e.src, e.dst, e.size]);
        }
        w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_memmap() {
        let m = parse(
            "<header><num>2</num><text_end>0x00160000</text_end><mediatype>1</mediatype></header>\
             <map><entry><src>0x100</src><dst>-0x10</dst><size>16</size></entry>\
             <entry><src>010</src><dst>0</dst><size>1</size></entry></map>",
        )
        .unwrap();
        assert_eq!(m.header.text_end, 0x0016_0000);
        assert_eq!(
            m.map[0],
            Entry {
                src: 0x100,
                dst: 0xFFFF_FFF0,
                size: 16
            }
        );
        assert_eq!(m.map[1].src, 8);
        assert_eq!(m.to_words().len(), 14 + 6);
        assert!(parse("<header><num>3</num></header><map></map>").is_none());
    }
}
