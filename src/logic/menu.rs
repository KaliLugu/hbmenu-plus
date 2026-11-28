//! Construction du menu : scan d'un dossier, chargement des entrées, tri.
//! Port de `menu-entry.c` et `menu-list.c` (hors rendu).

use std::io;
use std::sync::Arc;

use super::args::ArgData;
use super::descriptor::{Descriptor, TargetTitle};
use super::lang::{self, StrId};
use super::path;
use super::shortcut;
use super::smdh::{self, Smdh};
use super::tdsx;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryType {
    File,
    Folder,
    FileAssoc,
    FileOther,
}

/// Image candidate pour l'icône d'une entrée ; la première qui se charge gagne.
#[derive(Clone)]
pub enum IconSource {
    /// Grande icône SMDH (48×48 RGB565 tuilé).
    Smdh(Arc<Vec<u16>>),
    /// Fichier `.t3x` importé tel quel (64×64 attendu).
    T3x(Arc<Vec<u8>>),
    /// `.t3x` d'une association, recopié dans une texture 64×64 RGB565.
    AssocT3x(Arc<Vec<u8>>),
}

impl std::fmt::Debug for IconSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            IconSource::Smdh(_) => "Smdh",
            IconSource::T3x(_) => "T3x",
            IconSource::AssocT3x(_) => "AssocT3x",
        })
    }
}

/// Cible d'une association : une extension (`.nes`) ou un nom de fichier exact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssocTarget {
    Extension(String),
    Filename(String),
}

#[derive(Clone, Debug)]
pub struct MenuEntry {
    pub kind: EntryType,
    pub path: String,
    pub starpath: String,
    pub args: ArgData,
    pub name: String,
    pub description: String,
    pub author: String,
    pub assoc: Option<AssocTarget>,
    pub descriptor: Descriptor,
    pub icons: Vec<IconSource>,
    pub is_starred: bool,
    /// Titre choisi dans le sélecteur de titres.
    pub selected_title: Option<TargetTitle>,
}

impl MenuEntry {
    pub fn new(kind: EntryType, path: impl Into<String>) -> Self {
        Self {
            kind,
            path: path.into(),
            starpath: String::new(),
            args: ArgData::new(),
            name: String::new(),
            description: String::new(),
            author: String::new(),
            assoc: None,
            descriptor: Descriptor::default(),
            icons: Vec::new(),
            is_starred: false,
            selected_title: None,
        }
    }

    /// Port de `menuEntryParseSmdh`.
    pub fn apply_smdh(&mut self, s: &Smdh, lang: usize) {
        self.icons
            .insert(0, IconSource::Smdh(Arc::new(s.big_icon())));
        self.name = s.short_description(lang);
        self.description = s.long_description(lang);
        self.author = s.publisher(lang);
    }
}

/// Entrée de dossier renvoyée par le système de fichiers.
#[derive(Clone, Debug)]
pub struct DirEnt {
    pub name: String,
    pub is_dir: bool,
    pub hidden: bool,
}

/// Accès au système de fichiers, abstrait pour pouvoir lire l'attribut
/// « caché » sur 3DS et tester sur PC.
pub trait Fs: Send + Sync {
    fn list_dir(&self, path: &str) -> io::Result<Vec<DirEnt>>;

    fn is_file(&self, path: &str) -> bool {
        std::fs::metadata(path).is_ok_and(|m| m.is_file())
    }
}

/// Implémentation `std::fs` (pas d'attribut caché).
pub struct StdFs;

impl Fs for StdFs {
    fn list_dir(&self, path: &str) -> io::Result<Vec<DirEnt>> {
        std::fs::read_dir(path)?
            .map(|e| {
                let e = e?;
                Ok(DirEnt {
                    name: e.file_name().to_string_lossy().into_owned(),
                    is_dir: e.file_type()?.is_dir(),
                    hidden: false,
                })
            })
            .collect()
    }
}

/// Contexte de chargement des entrées.
pub struct ScanCtx<'a> {
    pub fs: &'a dyn Fs,
    /// Langue système (index `CFG_Language`).
    pub lang: usize,
    /// Le loader sait cibler un titre (sinon HANS est masqué).
    pub can_use_titles: bool,
    /// Racine du périphérique, `"sdmc:"` sur console.
    pub root_base: &'a str,
    /// Dossier de départ, jamais traité comme un bundle (`"sdmc:/3ds"`).
    pub start_dir: &'a str,
    /// Associations de fichiers chargées.
    pub assocs: &'a [MenuEntry],
}

fn read_file(path: &str) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

fn read_smdh(path: &str) -> Option<Smdh> {
    Smdh::from_bytes(&read_file(path)?)
}

/// Port de `menuEntryLoad`. Renvoie `false` si l'entrée doit être ignorée.
pub fn load_entry(ctx: &ScanCtx, me: &mut MenuEntry, name: &str, mut shortcut: bool) -> bool {
    let mut is_bundle = false;
    me.name = name.to_string();
    me.starpath = format!("{}.star", me.path);

    if me.kind == EntryType::Folder && me.path != ctx.start_dir {
        // Le dossier est-il un bundle d'application ?
        let mut found = None;
        let mut assoc_flag = false;
        for candidate in [
            format!("{}/boot.3dsx", me.path),
            format!("{}/{}.3dsx", me.path, name),
        ] {
            if ctx.fs.is_file(&candidate) {
                found = Some(candidate);
                break;
            }
        }
        if found.is_none() && !ctx.assocs.is_empty() {
            assoc_flag = true;
            if let Ok(list) = ctx.fs.list_dir(&me.path) {
                for d in list.iter().filter(|d| !d.name.starts_with('.')) {
                    let matches = ctx
                        .assocs
                        .iter()
                        .any(|a| a.assoc == Some(AssocTarget::Filename(d.name.clone())));
                    if matches {
                        let p = path::join(&me.path, &d.name);
                        if ctx.fs.is_file(&p) {
                            found = Some(p);
                        }
                    }
                }
            }
        }
        if let Some(p) = found {
            is_bundle = true;
            shortcut = false;
            me.kind = if assoc_flag {
                EntryType::FileOther
            } else {
                EntryType::File
            };
            me.path = p;
        }
    }

    if me.kind == EntryType::Folder {
        me.description = lang::get(ctx.lang, StrId::Directory).to_string();
    }

    if me.kind == EntryType::File {
        me.name = name.to_string();
        me.description = lang::get(ctx.lang, StrId::DefaultLongTitle).to_string();
        me.author = lang::get(ctx.lang, StrId::DefaultPublisher).to_string();

        let sc = if shortcut {
            let Some(sc) = shortcut::load(&me.path) else {
                return false;
            };
            let exe = format!("{}{}", ctx.root_base, sc.executable);
            if !ctx.fs.is_file(&exe) {
                return false;
            }
            me.path = exe;
            Some(sc)
        } else {
            None
        };

        let mut smdh = sc
            .as_ref()
            .and_then(|sc| sc.icon.as_deref())
            .and_then(read_smdh);
        if smdh.is_none() {
            smdh = std::fs::File::open(&me.path)
                .ok()
                .and_then(|mut f| tdsx::read_embedded_smdh(&mut f));
        }
        if smdh.is_none() && is_bundle {
            smdh = read_smdh(&path::with_extension(&me.path, ".smdh"))
                .or_else(|| read_smdh(&format!("{}/icon.smdh", path::dirname(&me.path))));
        }

        if let Some(s) = &smdh {
            me.apply_smdh(s, ctx.lang);
            // HANS n'est affiché que si le loader peut cibler un titre
            if me.name == "HANS" && !ctx.can_use_titles {
                return false;
            }
            me.description = smdh::fix_space_newline(&me.description);
        }

        if let Some(sc) = &sc {
            if let Some(n) = &sc.name {
                me.name = n.clone();
            }
            if let Some(d) = &sc.description {
                me.description = d.clone();
            }
            if let Some(a) = &sc.author {
                me.author = a.clone();
            }
        }

        match sc
            .as_ref()
            .and_then(|sc| sc.descriptor.as_deref())
            .filter(|d| ctx.fs.is_file(d))
        {
            Some(d) => me.descriptor.load(d),
            None => {
                let mut xml = path::with_extension(&me.path, ".xml");
                if !ctx.fs.is_file(&xml) && is_bundle {
                    xml = format!("{}/descriptor.xml", path::dirname(&me.path));
                }
                if ctx.fs.is_file(&xml) {
                    me.descriptor.load(&xml);
                }
            }
        }

        me.args = ArgData::new();
        me.args.add_str(&me.path);
        if let Some(arg) = sc
            .as_ref()
            .and_then(|sc| sc.arg.as_deref())
            .filter(|a| !a.is_empty())
        {
            me.args.add_from_string(arg);
        }
    }

    if me.kind == EntryType::FileOther {
        return resolve_file_other(ctx, me);
    }

    me.is_starred = me.kind == EntryType::File && ctx.fs.is_file(&me.starpath);
    true
}

/// Fichier quelconque : cherche une association qui sait l'ouvrir.
fn resolve_file_other(ctx: &ScanCtx, me: &mut MenuEntry) -> bool {
    for a in ctx.assocs {
        let matches = match &a.assoc {
            Some(AssocTarget::Extension(ext)) => path::extension(&me.path) == ext,
            Some(AssocTarget::Filename(f)) => path::basename(&me.path) == f,
            None => false,
        };
        if !matches {
            continue;
        }
        me.kind = EntryType::File;

        // Icône : SMDH à côté du fichier, sinon .t3x à côté, sinon celle de l'association
        me.icons.clear();
        if let Some(bytes) = read_file(&path::with_extension(&me.path, ".t3x")) {
            me.icons.push(IconSource::T3x(Arc::new(bytes)));
        }
        me.icons.extend(a.icons.iter().map(|i| match i {
            IconSource::T3x(b) => IconSource::AssocT3x(b.clone()),
            other => other.clone(),
        }));

        match read_smdh(&path::with_extension(&me.path, ".smdh")) {
            Some(s) => me.apply_smdh(&s, ctx.lang),
            None => {
                me.author = a.author.clone();
                me.description = a.description.clone();
            }
        }

        // Arguments : ceux de l'association, `%f` remplacé par le fichier
        me.args = ArgData::new();
        let mut f_token = false;
        for (i, src) in a.args.args().iter().enumerate() {
            if i > 0 {
                if let Some(pos) = src.find('%') {
                    let escaped = pos > 0 && src.as_bytes()[pos - 1] == b'\\';
                    if !escaped && src[pos + 1..].starts_with('f') {
                        me.args
                            .add_str(&format!("{}{}{}", &src[..pos], me.path, &src[pos + 2..]));
                        f_token = true;
                        continue;
                    }
                }
            }
            me.args.add_str(src);
        }
        if !f_token {
            let p = me.path.clone();
            me.args.add_str(&p);
        }
        me.path = a.path.clone();
        return true;
    }
    false
}

/// Ordre du menu : favoris d'abord, puis dossiers, puis nom sans casse.
pub fn compare(a: &MenuEntry, b: &MenuEntry) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if a.is_starred != b.is_starred {
        return if a.is_starred { Less } else { Greater };
    }
    if a.kind == b.kind {
        return path::strcasecmp(&a.name, &b.name);
    }
    if a.kind == EntryType::Folder {
        Less
    } else {
        Greater
    }
}

pub fn sort(entries: &mut [MenuEntry]) {
    entries.sort_by(compare);
}

/// Résultat d'un scan de dossier.
#[derive(Debug, Default)]
pub struct Listing {
    pub dirname: String,
    pub entries: Vec<MenuEntry>,
}

/// Port de `menuScan` : liste `dir`, charge et trie les entrées.
pub fn scan(ctx: &ScanCtx, dir: &str) -> io::Result<Listing> {
    let list = ctx.fs.list_dir(dir)?;
    let mut entries = Vec::new();
    for d in list {
        if d.hidden || d.name.starts_with('.') {
            continue;
        }
        let mut shortcut = false;
        let kind = if d.is_dir {
            EntryType::Folder
        } else {
            let ext = path::extension(&d.name);
            if path::strcasecmp(ext, ".3dsx").is_eq() {
                EntryType::File
            } else if path::strcasecmp(ext, ".xml").is_eq() {
                shortcut = true;
                EntryType::File
            } else {
                EntryType::FileOther
            }
        };
        let mut me = MenuEntry::new(kind, path::join(dir, &d.name));
        if load_entry(ctx, &mut me, &d.name, shortcut) {
            entries.push(me);
        }
    }
    sort(&mut entries);
    Ok(Listing {
        dirname: dir.to_string(),
        entries,
    })
}

/// Bascule le favori (fichier `.star` à côté de l'entrée).
pub fn toggle_star(me: &mut MenuEntry) {
    me.is_starred = !me.is_starred;
    if me.is_starred {
        let _ = std::fs::File::create(&me.starpath);
    } else {
        let _ = std::fs::remove_file(&me.starpath);
    }
}

/// Crée les dossiers attendus au démarrage (port de `menuStartupPath`).
pub fn ensure_startup_dirs(root_base: &str) {
    for d in [
        "/3ds",
        "/config",
        "/config/3ds-hbmenu",
        "/config/3ds-hbmenu/fileassoc",
        "/config/3ds-hbmenu/themes",
    ] {
        let _ = std::fs::create_dir(format!("{root_base}{d}"));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    pub(crate) fn tempdir(tag: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("hbc-rs-test-{}-{tag}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub(crate) fn ctx<'a>(root: &'a str, start: &'a str, assocs: &'a [MenuEntry]) -> ScanCtx<'a> {
        ScanCtx {
            fs: &StdFs,
            lang: 1,
            can_use_titles: false,
            root_base: root,
            start_dir: start,
            assocs,
        }
    }

    #[test]
    fn scan_directory() {
        let root = tempdir("scan");
        let r = root.to_str().unwrap();
        let d3ds = root.join("3ds");
        std::fs::create_dir_all(d3ds.join("games")).unwrap();
        std::fs::create_dir_all(d3ds.join("Checkpoint")).unwrap();
        std::fs::create_dir_all(d3ds.join(".hidden")).unwrap();
        let smdh = smdh::sample("Checkpoint", "Save  manager", "Bernardo");
        std::fs::write(
            d3ds.join("Checkpoint/Checkpoint.3dsx"),
            tdsx::sample_3dsx(b"", Some(&smdh)),
        )
        .unwrap();
        std::fs::write(d3ds.join("zeta.3dsx"), tdsx::sample_3dsx(b"", None)).unwrap();
        std::fs::write(d3ds.join("alpha.3dsx"), tdsx::sample_3dsx(b"", None)).unwrap();
        std::fs::write(d3ds.join("alpha.3dsx.star"), b"").unwrap();
        std::fs::write(d3ds.join("readme.txt"), b"x").unwrap();
        std::fs::write(
            d3ds.join("short.xml"),
            "<shortcut><executable>/3ds/zeta.3dsx</executable><arg>--x \"a b\"</arg><name>Zeta SC</name></shortcut>",
        )
        .unwrap();

        let start = format!("{r}/3ds");
        let l = scan(&ctx(r, &start, &[]), &start).unwrap();
        let names: Vec<_> = l.entries.iter().map(|e| e.name.as_str()).collect();
        // favori, puis dossier "games", puis fichiers triés (le bundle est un fichier)
        assert_eq!(
            names,
            ["alpha.3dsx", "games", "Checkpoint", "Zeta SC", "zeta.3dsx"]
        );

        let cp = &l.entries[2];
        assert_eq!(cp.kind, EntryType::File);
        assert!(cp.path.ends_with("Checkpoint/Checkpoint.3dsx"));
        assert_eq!(cp.description, "Save\nmanager");
        assert_eq!(cp.author, "Bernardo");
        assert!(matches!(cp.icons[0], IconSource::Smdh(_)));

        let sc = &l.entries[3];
        assert!(sc.path.ends_with("/3ds/zeta.3dsx"));
        assert_eq!(sc.args.args()[1..], ["--x", "a b"]);
        assert_eq!(l.entries[4].author, "Unknown author");
    }

    #[test]
    fn sort_order() {
        let mk = |k, n: &str, s| {
            let mut e = MenuEntry::new(k, n);
            e.name = n.into();
            e.is_starred = s;
            e
        };
        let mut v = vec![
            mk(EntryType::File, "b", false),
            mk(EntryType::Folder, "z", false),
            mk(EntryType::File, "A", false),
            mk(EntryType::File, "c", true),
        ];
        sort(&mut v);
        let n: Vec<_> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(n, ["c", "z", "A", "b"]);
    }
}
