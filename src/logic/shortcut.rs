//! Raccourcis XML `<shortcut>` (port de `shortcut.cpp`).

use super::xml;

#[derive(Debug, Default, Clone)]
pub struct Shortcut {
    pub executable: String,
    /// Chemin du descripteur ; par défaut le fichier du raccourci lui-même.
    pub descriptor: Option<String>,
    pub icon: Option<String>,
    pub arg: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
}

pub fn parse(src: &str, own_path: &str) -> Option<Shortcut> {
    let doc = xml::parse(src)?;
    let sc = doc.child("shortcut")?;
    let executable = sc.child_text("executable")?.to_string();
    let descriptor = match sc.child("descriptor") {
        Some(d) => d.text().map(str::to_string),
        None => Some(own_path.to_string()),
    };
    let s = |k: &str| sc.child_text(k).map(str::to_string);
    Some(Shortcut {
        executable,
        descriptor,
        icon: s("icon"),
        arg: s("arg"),
        name: s("name"),
        description: s("description"),
        author: s("author"),
    })
}

pub fn load(path: &str) -> Option<Shortcut> {
    let bytes = std::fs::read(path).ok()?;
    parse(&String::from_utf8_lossy(&bytes), path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_shortcut() {
        let sc = super::parse(
            "<shortcut><executable>/3ds/x.3dsx</executable><arg>-a \"b c\"</arg><name>X</name></shortcut>",
            "sdmc:/3ds/x.xml",
        )
        .unwrap();
        assert_eq!(sc.executable, "/3ds/x.3dsx");
        assert_eq!(sc.arg.as_deref(), Some("-a \"b c\""));
        assert_eq!(sc.descriptor.as_deref(), Some("sdmc:/3ds/x.xml"));
        assert!(sc.icon.is_none());
        assert!(super::parse("<shortcut><name>X</name></shortcut>", "p").is_none());
    }
}
