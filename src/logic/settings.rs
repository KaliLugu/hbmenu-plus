//! Paramètres utilisateur : `sdmc:/config/3ds-hbmenu/settings.cfg`.

use super::libconfig::{self, Value};
use super::theme::Effects;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Dossier du thème choisi (`""` = thème intégré).
    pub theme: String,
    pub wave: bool,
    pub bubbles: bool,
    pub logo_motion: bool,
    pub clock: bool,
    /// Vérifier et installer les releases GitHub au démarrage.
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: String::new(),
            wave: true,
            bubbles: true,
            logo_motion: true,
            clock: true,
            auto_update: true,
        }
    }
}

fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

impl Settings {
    pub fn parse(src: &str) -> Settings {
        let mut s = Settings::default();
        let Ok(root) = libconfig::parse(src) else {
            return s;
        };
        let Some(g) = root.get("settings") else {
            return s;
        };
        if let Some(t) = g.get_str("theme") {
            s.theme = t.to_string();
        }
        for (k, slot) in [
            ("wave", &mut s.wave),
            ("bubbles", &mut s.bubbles),
            ("logo_motion", &mut s.logo_motion),
            ("clock", &mut s.clock),
            ("auto_update", &mut s.auto_update),
        ] {
            if let Some(Value::Bool(b)) = g.get(k) {
                *slot = *b;
            }
        }
        s
    }

    pub fn to_cfg(&self) -> String {
        format!(
            "# Paramètres de hbc-rs\nsettings = {{\n  theme = {};\n  wave = {};\n  bubbles = {};\n  logo_motion = {};\n  clock = {};\n  auto_update = {};\n}};\n",
            quote(&self.theme),
            self.wave,
            self.bubbles,
            self.logo_motion,
            self.clock,
            self.auto_update
        )
    }

    pub fn load(path: &str) -> Settings {
        std::fs::read(path)
            .map(|b| Settings::parse(&String::from_utf8_lossy(&b)))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &str) -> std::io::Result<()> {
        std::fs::write(path, self.to_cfg())
    }

    /// Effets finaux : il faut que le thème ET l'utilisateur les activent.
    pub fn effective(&self, theme: &Effects) -> Effects {
        Effects {
            wave: theme.wave && self.wave,
            bubbles: theme.bubbles && self.bubbles,
            logo_motion: theme.logo_motion && self.logo_motion,
            clock: theme.clock && self.clock,
            version: theme.version,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let s = Settings {
            theme: "nuit \"2\"".into(),
            wave: false,
            bubbles: true,
            logo_motion: false,
            clock: true,
            auto_update: false,
        };
        assert_eq!(Settings::parse(&s.to_cfg()), s);
        assert_eq!(Settings::parse("n'importe quoi"), Settings::default());
        let e = s.effective(&Effects {
            bubbles: false,
            ..Default::default()
        });
        assert!(!e.wave && !e.bubbles && !e.logo_motion && e.clock);
    }
}
