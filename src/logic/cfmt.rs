//! Mini-formateur façon `printf` pour les chaînes traduites, qui contiennent
//! des spécificateurs C (`%s`, `%d`, `%lu`, `%08lX`, `%zu`…).

use std::fmt::Write;

/// Argument d'un format C.
#[derive(Clone, Copy, Debug)]
pub enum Arg<'a> {
    Str(&'a str),
    Int(i64),
    UInt(u64),
}

impl<'a> From<&'a str> for Arg<'a> {
    fn from(s: &'a str) -> Self {
        Arg::Str(s)
    }
}
impl From<i32> for Arg<'_> {
    fn from(v: i32) -> Self {
        Arg::Int(v.into())
    }
}
impl From<u32> for Arg<'_> {
    fn from(v: u32) -> Self {
        Arg::UInt(v.into())
    }
}
impl From<usize> for Arg<'_> {
    fn from(v: usize) -> Self {
        Arg::UInt(v as u64)
    }
}
impl From<u8> for Arg<'_> {
    fn from(v: u8) -> Self {
        Arg::UInt(v.into())
    }
}

/// Formate `fmt` avec `args`. Les spécificateurs sans argument restent vides.
pub fn format(fmt: &str, args: &[Arg]) -> String {
    let mut out = String::with_capacity(fmt.len() + 16);
    let mut args = args.iter();
    let mut chars = fmt.chars().peekable();

    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut zero = false;
        let mut left = false;
        let mut width = 0usize;
        loop {
            match chars.peek() {
                Some('0') => zero = true,
                Some('-') => left = true,
                Some('+') | Some(' ') | Some('#') => {}
                _ => break,
            }
            chars.next();
        }
        while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
            width = width * 10 + d as usize;
            chars.next();
        }
        if chars.peek() == Some(&'.') {
            chars.next();
            while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                chars.next();
            }
        }
        while matches!(chars.peek(), Some('l' | 'h' | 'z' | 'j' | 't' | 'L')) {
            chars.next();
        }
        let Some(conv) = chars.next() else {
            out.push('%');
            break;
        };

        let body = match conv {
            '%' => {
                out.push('%');
                continue;
            }
            'd' | 'i' => match args.next() {
                Some(Arg::Int(v)) => v.to_string(),
                Some(Arg::UInt(v)) => (*v as i64).to_string(),
                Some(Arg::Str(s)) => s.to_string(),
                None => String::new(),
            },
            'u' => match args.next() {
                Some(Arg::Int(v)) => (*v as u64).to_string(),
                Some(Arg::UInt(v)) => v.to_string(),
                Some(Arg::Str(s)) => s.to_string(),
                None => String::new(),
            },
            'x' | 'X' => {
                let v = match args.next() {
                    Some(Arg::Int(v)) => *v as u64,
                    Some(Arg::UInt(v)) => *v,
                    _ => 0,
                };
                let mut s = String::new();
                if conv == 'x' {
                    let _ = write!(s, "{v:x}");
                } else {
                    let _ = write!(s, "{v:X}");
                }
                s
            }
            's' => match args.next() {
                Some(Arg::Str(s)) => s.to_string(),
                Some(Arg::Int(v)) => v.to_string(),
                Some(Arg::UInt(v)) => v.to_string(),
                None => String::new(),
            },
            other => {
                // Spécificateur non géré : on le recopie tel quel
                out.push('%');
                out.push(other);
                continue;
            }
        };

        let pad = width.saturating_sub(body.chars().count());
        if left {
            out.push_str(&body);
            out.extend(std::iter::repeat_n(' ', pad));
        } else if zero && conv != 's' {
            let (sign, digits) = match body.strip_prefix('-') {
                Some(rest) => ("-", rest),
                None => ("", body.as_str()),
            };
            out.push_str(sign);
            out.extend(std::iter::repeat_n('0', pad));
            out.push_str(digits);
        } else {
            out.extend(std::iter::repeat_n(' ', pad));
            out.push_str(&body);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_specifiers() {
        assert_eq!(
            format(
                "%08lX%08lX@%d",
                &[0x40000u32.into(), 0xABCu32.into(), 2i32.into()]
            ),
            "0004000000000ABC@2"
        );
        assert_eq!(
            format("[%s:%d]", &["recv".into(), (-5i32).into()]),
            "[recv:-5]"
        );
        assert_eq!(
            format(
                "%lu.%lu.%lu.%lu, Port: %d",
                &[
                    192u32.into(),
                    168u32.into(),
                    1u32.into(),
                    2u32.into(),
                    17491i32.into()
                ]
            ),
            "192.168.1.2, Port: 17491"
        );
        assert_eq!(
            format("%zu / %zu KiB", &[3usize.into(), 10usize.into()]),
            "3 / 10 KiB"
        );
        assert_eq!(format("100%%", &[]), "100%");
        assert_eq!(format("x:\n%s", &[]), "x:\n");
    }
}
