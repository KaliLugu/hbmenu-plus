//! Associations de fichiers (`sdmc:/config/3ds-hbmenu/fileassoc/*.cfg`),
//! port de `menuEntryFileAssocLoad` et `menuFileAssocScan`.

use std::sync::Arc;

use super::libconfig;
use super::menu::{self, AssocTarget, EntryType, IconSource, MenuEntry, ScanCtx};
use super::path;

/// Charge un fichier `.cfg` ; renvoie une entrée par cible valide.
pub fn load(ctx: &ScanCtx, cfg_path: &str) -> Vec<MenuEntry> {
    let Ok(bytes) = std::fs::read(cfg_path) else {
        return Vec::new();
    };
    let Ok(cfg) = libconfig::parse(&String::from_utf8_lossy(&bytes)) else {
        return Vec::new();
    };
    let Some(fa) = cfg.get("fileassoc") else {
        return Vec::new();
    };

    let base = ctx.root_base;
    let Some(app_path) = fa.get_str("app_path").map(|p| format!("{base}{p}")) else {
        return Vec::new();
    };
    let main_icon = fa.get_str("icon_path").map(|p| format!("{base}{p}"));
    let app_args = fa.get("app_args");
    let Some(targets) = fa.get("targets") else {
        return Vec::new();
    };
    let targets = targets.elems();
    if targets.is_empty() {
        return Vec::new();
    }

    // Métadonnées de l'application cible
    let mut app = MenuEntry::new(EntryType::File, app_path.clone());
    if !menu::load_entry(ctx, &mut app, path::basename(&app_path), false) {
        return Vec::new();
    }

    let read_icon = |p: &Option<String>| {
        p.as_deref()
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| IconSource::T3x(Arc::new(b)))
    };
    let main_icon = read_icon(&main_icon);

    let mut out = Vec::new();
    for t in targets {
        let non_empty = |k| t.get_str(k).filter(|s| !s.is_empty()).map(str::to_string);
        let assoc = match (non_empty("file_extension"), non_empty("filename")) {
            (Some(ext), None) => AssocTarget::Extension(ext),
            (None, Some(f)) => AssocTarget::Filename(f),
            _ => continue,
        };
        let mut e = MenuEntry::new(EntryType::FileAssoc, app_path.clone());
        e.author = app.author.clone();
        e.description = app.description.clone();
        e.assoc = Some(assoc);
        e.icons.extend(read_icon(
            &t.get_str("icon_path").map(|p| format!("{base}{p}")),
        ));
        e.icons.extend(main_icon.clone());
        e.args.add_str(&app_path);
        if let Some(args) = t.get("app_args").or(app_args) {
            for a in args.elems().into_iter().filter_map(|v| v.as_str()) {
                e.args.add_str(a);
            }
        }
        out.push(e);
    }
    out
}

/// Charge tous les `.cfg` d'un dossier.
pub fn scan(ctx: &ScanCtx, dir: &str) -> Vec<MenuEntry> {
    let Ok(list) = ctx.fs.list_dir(dir) else {
        return Vec::new();
    };
    list.iter()
        .filter(|d| {
            !d.name.starts_with('.') && path::strcasecmp(path::extension(&d.name), ".cfg").is_eq()
        })
        .flat_map(|d| load(ctx, &path::join(dir, &d.name)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::menu::tests::{ctx, tempdir};
    use crate::logic::{smdh, tdsx};

    #[test]
    fn file_association() {
        let root = tempdir("assoc");
        let r = root.to_str().unwrap();
        let d3ds = root.join("3ds");
        let cfgdir = root.join("config/3ds-hbmenu/fileassoc");
        std::fs::create_dir_all(d3ds.join("roms/MyGame")).unwrap();
        std::fs::create_dir_all(&cfgdir).unwrap();
        let s = smdh::sample("NES Emu", "Emulator", "Dev");
        std::fs::write(d3ds.join("nes.3dsx"), tdsx::sample_3dsx(b"", Some(&s))).unwrap();
        std::fs::write(d3ds.join("nes.t3x"), b"t3x").unwrap();
        std::fs::write(
            cfgdir.join("nes.cfg"),
            r#"fileassoc = { app_path = "/3ds/nes.3dsx"; icon_path = "/3ds/nes.t3x"; app_args = ["--rom=%f", "-v"];
                targets = ( { file_extension = ".nes"; }, { filename = "game.bin"; app_args = ["%f"]; }, { } ); };"#,
        )
        .unwrap();
        std::fs::write(d3ds.join("roms/mario.nes"), b"rom").unwrap();
        std::fs::write(d3ds.join("roms/other.gb"), b"rom").unwrap();
        std::fs::write(d3ds.join("roms/MyGame/game.bin"), b"rom").unwrap();

        let start = format!("{r}/3ds");
        let assocs = scan(&ctx(r, &start, &[]), cfgdir.to_str().unwrap());
        assert_eq!(assocs.len(), 2);
        assert_eq!(assocs[0].author, "Dev");

        let roms = format!("{r}/3ds/roms");
        let l = menu::scan(&ctx(r, &start, &assocs), &roms).unwrap();
        let names: Vec<_> = l.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["mario.nes", "MyGame"]);

        let mario = &l.entries[0];
        assert!(mario.path.ends_with("/3ds/nes.3dsx"));
        let args = mario.args.args();
        assert!(args[0].ends_with("/3ds/nes.3dsx"));
        assert!(args[1].starts_with("--rom=") && args[1].ends_with("roms/mario.nes"));
        assert_eq!(args[2], "-v");
        assert!(matches!(mario.icons[0], IconSource::AssocT3x(_)));

        let bundle = &l.entries[1];
        assert_eq!(bundle.kind, EntryType::File);
        assert!(bundle.args.args()[1].ends_with("MyGame/game.bin"));
    }
}
