//! Thèmes installables : `sdmc:/config/3ds-hbmenu/themes/<dossier>/theme.cfg`.
//!
//! ```text
//! theme = {
//!   name = "Nuit étoilée";  author = "moi";  description = "…";
//!   background_top = "top.png";       # 400×240 conseillé (étiré sinon)
//!   background_bottom = "bottom.png"; # 320×240 conseillé
//!   logo = "logo.png";                # remplace le logo « The Homebrew Launcher »
//!   title = "Mon launcher";           # ou un texte à la place du logo
//!   show_logo = true;                 # false : ni logo ni titre
//!   colors = { top_background = "#0084FF"; text = "#545454"; … };
//!   effects = { wave = true; bubbles = true; logo_motion = true; clock = true; version = true; };
//! };
//! ```
//! Couleurs : `"#RRGGBB"` ou `"#RRGGBBAA"`. Tout est optionnel.

use super::libconfig::{self, Value};
use super::path;
use super::store;

/// Couleur au format GPU (`0xAABBGGRR`, comme les constantes de l'original).
pub type Abgr = u32;

/// `"#RRGGBB"` / `"#RRGGBBAA"` → `0xAABBGGRR`.
pub fn parse_color(s: &str) -> Option<Abgr> {
    let h = s.trim().strip_prefix('#')?;
    if !(h.len() == 6 || h.len() == 8) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    let (r, g, b, a) = if h.len() == 6 {
        (v >> 16, (v >> 8) & 0xFF, v & 0xFF, 0xFF)
    } else {
        (v >> 24, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF)
    };
    Some((a << 24) | (b << 16) | (g << 8) | r)
}

/// Composantes flottantes `(r, g, b, a)` d'une couleur ABGR.
pub fn rgba_f32(c: Abgr) -> (f32, f32, f32, f32) {
    let f = |s: u32| ((c >> s) & 0xFF) as f32 / 255.0;
    (f(0), f(8), f(16), f(24))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub top_background: Abgr,
    pub bottom_background: Abgr,
    pub wave_highlight: Abgr,
    pub wave_color: Abgr,
    pub bubble: Abgr,
    /// Texte des bulles d'application et des panneaux.
    pub text: Abgr,
    /// Texte de l'écran du haut (heure, version, titre).
    pub hud_text: Abgr,
    pub panel: Abgr,
    pub bar: Abgr,
    pub entry: Abgr,
    pub entry_starred: Abgr,
    pub selection: Abgr,
}

impl Default for Palette {
    /// Couleurs de l'original.
    fn default() -> Self {
        Palette {
            top_background: 0xFFFF_8400,
            bottom_background: 0xFFFF_A342,
            wave_highlight: 0xFFFF_FFFF,
            wave_color: 0xFFFF_A342,
            bubble: 0xFFFF_FFFF,
            text: 0xFF54_5454,
            hud_text: 0xFFFF_FFFF,
            panel: 0x80FF_FFFF,
            bar: 0x60FF_FFFF,
            entry: 0xFFFF_FFFF,
            entry_starred: 0xFFD0_FFFF,
            selection: 0x8080_8080,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effects {
    pub wave: bool,
    pub bubbles: bool,
    pub logo_motion: bool,
    pub clock: bool,
    pub version: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Effects {
            wave: true,
            bubbles: true,
            logo_motion: true,
            clock: true,
            version: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Theme {
    /// Nom du dossier (`""` pour le thème intégré).
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub palette: Palette,
    pub effects: Effects,
    /// Chemins complets des images.
    pub background_top: Option<String>,
    pub background_bottom: Option<String>,
    pub logo: Option<String>,
    pub title: Option<String>,
    pub hide_logo: bool,
    /// Version, for a theme installed from the store.
    pub store_version: Option<u32>,
}

impl Theme {
    /// Thème intégré (apparence de l'original).
    pub fn builtin(name: &str) -> Theme {
        Theme {
            name: name.to_string(),
            author: "hbmenu team".into(),
            ..Default::default()
        }
    }
}

fn get_bool(v: Option<&Value>) -> Option<bool> {
    match v? {
        Value::Bool(b) => Some(*b),
        Value::Int(i) => Some(*i != 0),
        _ => None,
    }
}

/// Analyse un `theme.cfg` ; `dir` = dossier du thème (pour les images).
pub fn parse(src: &str, dir: &str) -> Result<Theme, String> {
    let root = libconfig::parse(src).map_err(|e| format!("ligne {} : {}", e.line, e.msg))?;
    let t = root.get("theme").ok_or("groupe `theme` absent")?;
    let id = path::basename(dir).to_string();
    let file = |k: &str| {
        t.get_str(k)
            .filter(|s| !s.is_empty())
            .map(|f| path::join(dir, f))
    };

    let mut theme = Theme {
        name: t.get_str("name").unwrap_or(&id).to_string(),
        author: t.get_str("author").unwrap_or("").to_string(),
        description: t.get_str("description").unwrap_or("").to_string(),
        id,
        background_top: file("background_top"),
        background_bottom: file("background_bottom"),
        logo: file("logo"),
        title: t
            .get_str("title")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        hide_logo: get_bool(t.get("show_logo")).map(|b| !b).unwrap_or(false),
        ..Default::default()
    };

    if let Some(c) = t.get("colors") {
        let p = &mut theme.palette;
        let slots: [(&str, &mut Abgr); 12] = [
            ("top_background", &mut p.top_background),
            ("bottom_background", &mut p.bottom_background),
            ("wave_highlight", &mut p.wave_highlight),
            ("wave_color", &mut p.wave_color),
            ("bubble", &mut p.bubble),
            ("text", &mut p.text),
            ("hud_text", &mut p.hud_text),
            ("panel", &mut p.panel),
            ("bar", &mut p.bar),
            ("entry", &mut p.entry),
            ("entry_starred", &mut p.entry_starred),
            ("selection", &mut p.selection),
        ];
        for (k, slot) in slots {
            if let Some(s) = c.get_str(k) {
                *slot = parse_color(s).ok_or_else(|| format!("couleur `{k}` invalide : {s}"))?;
            }
        }
    }

    if let Some(e) = t.get("effects") {
        let f = &mut theme.effects;
        for (k, slot) in [
            ("wave", &mut f.wave),
            ("bubbles", &mut f.bubbles),
            ("logo_motion", &mut f.logo_motion),
            ("clock", &mut f.clock),
            ("version", &mut f.version),
        ] {
            if let Some(b) = get_bool(e.get(k)) {
                *slot = b;
            }
        }
    }
    Ok(theme)
}

/// Loads the theme in folder `dir`.
pub fn load(dir: &str) -> Option<Theme> {
    let src = std::fs::read(path::join(dir, "theme.cfg")).ok()?;
    let mut t = parse(&String::from_utf8_lossy(&src), dir).ok()?;
    t.store_version = store::installed_version(dir);
    Some(t)
}

/// Adds or replaces an installed theme, keeping the order of `scan` after the
/// built-in theme (always first).
pub fn upsert(themes: &mut Vec<Theme>, t: Theme) {
    themes.retain(|o| o.id.is_empty() || !o.id.eq_ignore_ascii_case(&t.id));
    let at = themes
        .iter()
        .skip(1)
        .position(|o| path::strcasecmp(&o.name, &t.name).is_gt())
        .map_or(themes.len(), |i| i + 1);
    themes.insert(at, t);
}

/// Lists the installed themes (folders containing a `theme.cfg`), sorted by
/// name. Folders starting with `.` are leftovers of an interrupted install.
pub fn scan(dir: &str) -> Vec<Theme> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Theme> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .filter_map(|name| load(&path::join(dir, &name)))
        .collect();
    out.sort_by(|a, b| path::strcasecmp(&a.name, &b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        // Valeurs de l'original
        assert_eq!(parse_color("#0084FF"), Some(0xFFFF_8400));
        assert_eq!(parse_color("#FFFFFF80"), Some(0x80FF_FFFF));
        assert_eq!(parse_color("#545454"), Some(0xFF54_5454));
        assert_eq!(parse_color("0084FF"), None);
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(rgba_f32(0xFFFF_A342).0, 0x42 as f32 / 255.0);
    }

    #[test]
    fn parse_theme() {
        let t = parse(
            r##"theme = { name = "Nuit"; author = "moi"; background_top = "top.png"; title = "Salut";
                show_logo = true; colors = { text = "#E0E6FF"; panel = "#10142CC0"; };
                effects = { bubbles = false; logo_motion = 0; }; };"##,
            "sdmc:/config/3ds-hbmenu/themes/nuit",
        )
        .unwrap();
        assert_eq!(t.id, "nuit");
        assert_eq!(t.name, "Nuit");
        assert_eq!(
            t.background_top.as_deref(),
            Some("sdmc:/config/3ds-hbmenu/themes/nuit/top.png")
        );
        assert!(t.background_bottom.is_none());
        assert_eq!(t.palette.text, 0xFFFF_E6E0);
        assert_eq!(t.palette.top_background, Palette::default().top_background);
        assert!(!t.effects.bubbles && !t.effects.logo_motion && t.effects.wave);
        assert!(!t.hide_logo);
        assert!(parse("theme = { colors = { text = \"bleu\"; }; };", "x").is_err());
        assert!(parse("autre = 1;", "x").is_err());
    }

    #[test]
    fn upsert_keeps_order() {
        let t = |id: &str, name: &str| Theme {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        };
        let mut list = vec![Theme::builtin("Z"), t("a", "A"), t("c", "C")];
        upsert(&mut list, t("b", "b"));
        upsert(&mut list, t("a", "D"));
        let names: Vec<_> = list.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Z", "b", "C", "D"]);
    }

    #[test]
    fn bundled_themes_parse() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/themes");
        if std::path::Path::new(dir).is_dir() {
            let themes = scan(dir);
            for t in &themes {
                for f in [&t.background_top, &t.background_bottom, &t.logo]
                    .into_iter()
                    .flatten()
                {
                    let bytes = std::fs::read(f)
                        .unwrap_or_else(|_| panic!("{} : image manquante {f}", t.id));
                    assert!(
                        super::super::image::decode_png(&bytes).is_some(),
                        "{} : PNG illisible {f}",
                        t.id
                    );
                }
            }
            let n = std::fs::read_dir(dir)
                .unwrap()
                .filter(|e| e.as_ref().unwrap().path().is_dir())
                .count();
            assert_eq!(themes.len(), n, "un thème fourni ne se charge pas");
        }
    }
}
