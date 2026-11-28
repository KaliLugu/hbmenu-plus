//! Mini-DOM XML (remplace tinyxml2). Accepte plusieurs éléments racines,
//! comme les descripteurs et memmaps de l'original.

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

#[derive(Debug, Default, Clone)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    /// Texte direct de l'élément (concaténé), avant tout enfant comme `GetText`.
    pub text: Option<String>,
    pub children: Vec<Element>,
}

impl Element {
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// Booléen façon `QueryBoolAttribute` : `None` si absent ou invalide.
    pub fn attr_bool(&self, name: &str) -> Option<bool> {
        match self.attr(name)?.trim() {
            "1" | "true" | "True" | "TRUE" => Some(true),
            "0" | "false" | "False" | "FALSE" => Some(false),
            _ => None,
        }
    }

    /// Entier façon `QueryIntAttribute`.
    pub fn attr_int(&self, name: &str) -> Option<i32> {
        self.attr(name)?.trim().parse().ok()
    }

    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn child_text(&self, name: &str) -> Option<&str> {
        self.child(name).and_then(Element::text)
    }
}

/// Document : une pseudo-racine dont les enfants sont les éléments de premier niveau.
pub type Document = Element;

fn unescape_entity(name: &str) -> Option<String> {
    Some(match name {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        _ => {
            let code =
                if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16).ok()?
                } else {
                    name.strip_prefix('#')?.parse().ok()?
                };
            char::from_u32(code)?.to_string()
        }
    })
}

fn push_text(stack: &mut [Element], s: &str) {
    if let Some(top) = stack.last_mut() {
        // Comme tinyxml2, on ne garde que le texte situé avant le premier enfant
        if top.children.is_empty() {
            top.text.get_or_insert_with(String::new).push_str(s);
        }
    }
}

pub fn parse(src: &str) -> Option<Document> {
    let mut reader = Reader::from_str(src);
    let mut stack = vec![Element::default()];

    let start = |e: &quick_xml::events::BytesStart| -> Element {
        let name = AsRef::<str>::as_ref(&e.name()).to_string();
        let attrs = e
            .attributes()
            .flatten()
            .map(|a| {
                let k = AsRef::<str>::as_ref(&a.key).to_string();
                let v = a
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| a.value.to_string());
                (k, v)
            })
            .collect();
        Element {
            name,
            attrs,
            ..Default::default()
        }
    };

    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                let el = start(&e);
                stack.push(el);
            }
            Event::Empty(e) => {
                let el = start(&e);
                stack.last_mut()?.children.push(el);
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return None;
                }
                let mut el = stack.pop()?;
                if let Some(t) = &mut el.text {
                    let trimmed = t.trim();
                    if trimmed.is_empty() {
                        el.text = None;
                    } else if trimmed.len() != t.len() {
                        *t = trimmed.to_string();
                    }
                }
                stack.last_mut()?.children.push(el);
            }
            Event::Text(t) => {
                push_text(&mut stack, &t);
            }
            Event::CData(t) => {
                push_text(&mut stack, &t);
            }
            Event::GeneralRef(r) => {
                if let Some(s) = unescape_entity(&r.into_inner()) {
                    push_text(&mut stack, &s);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return None;
    }
    stack.pop()
}

pub fn parse_file(path: &str) -> Option<Document> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    parse(text.trim_start_matches('\u{feff}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_roots_and_entities() {
        let doc = parse(
            r#"<?xml version="1.0"?>
            <targets selectable="true"><title mediatype="2">0004000000030800</title></targets>
            <services autodetect="false"><request priority="2">soc:U</request></services>
            <x>a &amp; b</x>"#,
        )
        .unwrap();
        let t = doc.child("targets").unwrap();
        assert_eq!(t.attr_bool("selectable"), Some(true));
        let title = t.child("title").unwrap();
        assert_eq!(title.attr_int("mediatype"), Some(2));
        assert_eq!(title.text(), Some("0004000000030800"));
        assert_eq!(
            doc.child("services").unwrap().attr_bool("autodetect"),
            Some(false)
        );
        assert_eq!(doc.child_text("x"), Some("a & b"));
    }

    #[test]
    fn malformed() {
        assert!(parse("<a><b></a>").is_none());
    }
}
