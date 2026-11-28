//! Parseur minimal du format libconfig (fichiers `fileassoc/*.cfg`).
//!
//! Gère : groupes `{}`, tableaux `[]`, listes `()`, chaînes (échappements,
//! concaténation), entiers (décimal/hexa, suffixe `L`), flottants, booléens,
//! commentaires `#`, `//`, `/* */`.

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    List(Vec<Value>),
    Group(Vec<(String, Value)>),
}

impl Value {
    /// `config_setting_lookup` : membre d'un groupe.
    pub fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Group(items) => items.iter().find(|(k, _)| k == name).map(|(_, v)| v),
            _ => None,
        }
    }

    /// `config_setting_lookup_string`.
    pub fn get_str(&self, name: &str) -> Option<&str> {
        self.get(name)?.as_str()
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Éléments d'un tableau, d'une liste ou d'un groupe (`config_setting_get_elem`).
    pub fn elems(&self) -> Vec<&Value> {
        match self {
            Value::Array(v) | Value::List(v) => v.iter().collect(),
            Value::Group(v) => v.iter().map(|(_, v)| v).collect(),
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub msg: &'static str,
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

type R<T> = Result<T, ParseError>;

impl<'a> Parser<'a> {
    fn err<T>(&self, msg: &'static str) -> R<T> {
        let line = self.s[..self.i.min(self.s.len())]
            .iter()
            .filter(|&&c| c == b'\n')
            .count()
            + 1;
        Err(ParseError { line, msg })
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_ascii_whitespace() => self.i += 1,
                Some(b'#') => self.skip_line(),
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'/') => self.skip_line(),
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'*') => {
                    self.i += 2;
                    while self.i < self.s.len() && !self.s[self.i..].starts_with(b"*/") {
                        self.i += 1;
                    }
                    self.i = (self.i + 2).min(self.s.len());
                }
                _ => break,
            }
        }
    }

    fn skip_line(&mut self) {
        while let Some(c) = self.peek() {
            self.i += 1;
            if c == b'\n' {
                break;
            }
        }
    }

    fn name(&mut self) -> R<String> {
        let start = self.i;
        match self.peek() {
            Some(c) if c.is_ascii_alphabetic() || c == b'*' => self.i += 1,
            _ => return self.err("nom de paramètre attendu"),
        }
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'*') {
                self.i += 1;
            } else {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }

    fn settings(&mut self, close: Option<u8>) -> R<Vec<(String, Value)>> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            match (self.peek(), close) {
                (None, None) => return Ok(out),
                (None, Some(_)) => return self.err("fin de fichier inattendue"),
                (Some(c), Some(cl)) if c == cl => {
                    self.i += 1;
                    return Ok(out);
                }
                _ => {}
            }
            let name = self.name()?;
            self.skip_ws();
            match self.peek() {
                Some(b'=') | Some(b':') => self.i += 1,
                _ => return self.err("`=` ou `:` attendu"),
            }
            let v = self.value()?;
            self.skip_ws();
            if matches!(self.peek(), Some(b';') | Some(b',')) {
                self.i += 1;
            }
            out.push((name, v));
        }
    }

    fn values(&mut self, close: u8) -> R<Vec<Value>> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(close) {
                self.i += 1;
                return Ok(out);
            }
            out.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(c) if c == close => {}
                _ => return self.err("`,` attendue"),
            }
        }
    }

    fn string(&mut self) -> R<String> {
        let mut out = Vec::new();
        loop {
            // un littéral
            self.i += 1; // "
            loop {
                match self.peek() {
                    None => return self.err("chaîne non terminée"),
                    Some(b'"') => {
                        self.i += 1;
                        break;
                    }
                    Some(b'\\') => {
                        self.i += 1;
                        let c = self.peek().ok_or(ParseError {
                            line: 0,
                            msg: "échappement",
                        })?;
                        self.i += 1;
                        match c {
                            b'n' => out.push(b'\n'),
                            b't' => out.push(b'\t'),
                            b'r' => out.push(b'\r'),
                            b'f' => out.push(0x0C),
                            b'x' => {
                                let h = self.s.get(self.i..self.i + 2).unwrap_or(b"");
                                let v = std::str::from_utf8(h)
                                    .ok()
                                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                                match v {
                                    Some(v) => {
                                        out.push(v);
                                        self.i += 2;
                                    }
                                    None => return self.err("échappement \\x invalide"),
                                }
                            }
                            other => out.push(other),
                        }
                    }
                    Some(c) => {
                        out.push(c);
                        self.i += 1;
                    }
                }
            }
            // concaténation de littéraux adjacents
            self.skip_ws();
            if self.peek() != Some(b'"') {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    fn scalar(&mut self) -> R<Value> {
        let start = self.i;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+') {
                self.i += 1;
            } else {
                break;
            }
        }
        let tok = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("");
        let lower = tok.to_ascii_lowercase();
        if lower == "true" {
            return Ok(Value::Bool(true));
        }
        if lower == "false" {
            return Ok(Value::Bool(false));
        }
        let num = lower.trim_end_matches('l');
        let (neg, body) = match num.strip_prefix('-') {
            Some(b) => (true, b),
            None => (false, num.strip_prefix('+').unwrap_or(num)),
        };
        let int = if let Some(h) = body.strip_prefix("0x") {
            i64::from_str_radix(h, 16).ok()
        } else {
            body.parse::<i64>().ok()
        };
        if let Some(v) = int {
            return Ok(Value::Int(if neg { -v } else { v }));
        }
        if let Ok(f) = num.parse::<f64>() {
            return Ok(Value::Float(f));
        }
        self.err("valeur invalide")
    }

    fn value(&mut self) -> R<Value> {
        self.skip_ws();
        match self.peek() {
            Some(b'"') => self.string().map(Value::Str),
            Some(b'{') => {
                self.i += 1;
                self.settings(Some(b'}')).map(Value::Group)
            }
            Some(b'[') => {
                self.i += 1;
                self.values(b']').map(Value::Array)
            }
            Some(b'(') => {
                self.i += 1;
                self.values(b')').map(Value::List)
            }
            Some(_) => self.scalar(),
            None => self.err("valeur attendue"),
        }
    }
}

/// Analyse un fichier entier ; renvoie le groupe racine.
pub fn parse(src: &str) -> Result<Value, ParseError> {
    let mut p = Parser {
        s: src.as_bytes(),
        i: 0,
    };
    p.settings(None).map(Value::Group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_fileassoc() {
        let cfg = parse(
            r#"# association NES
            fileassoc = {
                app_path = "/3ds/" "nes.3dsx";   // concaténation
                app_args = ["--rom", "%f"];
                targets = (
                    { file_extension = ".nes"; },
                    { filename = "boot.nes"; icon_path = "/3ds/x.t3x"; app_args = ("%f"); }
                );
                n = 0x10; f = 1.5; b = TRUE;
            };"#,
        )
        .unwrap();
        let fa = cfg.get("fileassoc").unwrap();
        assert_eq!(fa.get_str("app_path"), Some("/3ds/nes.3dsx"));
        assert_eq!(fa.get("app_args").unwrap().elems().len(), 2);
        let targets = fa.get("targets").unwrap().elems();
        assert_eq!(targets[0].get_str("file_extension"), Some(".nes"));
        assert_eq!(targets[1].get_str("filename"), Some("boot.nes"));
        assert_eq!(fa.get("n"), Some(&Value::Int(16)));
        assert_eq!(fa.get("f"), Some(&Value::Float(1.5)));
        assert_eq!(fa.get("b"), Some(&Value::Bool(true)));
    }

    #[test]
    fn errors() {
        assert!(parse("a = ;").is_err());
        assert!(parse("a = \"x").is_err());
        assert_eq!(parse("/* rien */"), Ok(Value::Group(vec![])));
    }
}
