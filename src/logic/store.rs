//! Theme store: index of the `hbmenu-theme-db` repository, download queue and
//! installation.
//!
//! Network and threads are in `platform::store`. The TLS certificate is not
//! verified on the console, so nothing received is trusted: ids, file names,
//! sizes and contents are all checked here.

use std::collections::VecDeque;
use std::fs;
use std::io::Read;

use sha2::{Digest, Sha256};

use super::json::{self, Json};
use super::libconfig::{self, Value};
use super::path;
use super::theme::{self, Theme};

pub const BASE_URL: &str = "https://raw.githubusercontent.com/KaliLugu/hbmenu-theme-db/main/";
pub const INDEX: &str = "index.json";
pub const MAX_INDEX: usize = 2 * 1024 * 1024;
pub const MAX_ZIP: usize = 1024 * 1024 + 64 * 1024;
pub const MAX_THUMB: usize = 128 * 1024;

/// Written next to `theme.cfg`: tells store themes from hand-made ones.
const MARKER: &str = "store.cfg";
const FILES: [&str; 4] = ["theme.cfg", "top.png", "bottom.png", "logo.png"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreTheme {
    /// Also the folder name.
    pub id: String,
    pub name: String,
    /// GitHub account that published it.
    pub owner: String,
    pub description: String,
    pub version: u32,
    pub updated: String,
    pub size: usize,
    pub sha256: String,
}

impl StoreTheme {
    pub fn zip_url(&self) -> String {
        format!("{BASE_URL}zips/{}.zip", self.id)
    }

    pub fn thumb_url(&self) -> String {
        format!("{BASE_URL}thumbs/{}.png", self.id)
    }
}

/// Same rule as the store, so an id is always a safe folder name.
fn valid_id(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
}

/// Reads `index.json`, last updated first. Invalid entries are skipped.
pub fn parse_index(src: &str) -> Option<Vec<StoreTheme>> {
    let root = json::parse(src)?;
    if root.get("schema")?.as_f64()? != 1.0 {
        return None;
    }
    let entry = |t: &Json| {
        let s = |k: &str| t.get(k).and_then(Json::as_str).map(str::to_string);
        let n = |k: &str| t.get(k).and_then(Json::as_f64);
        let theme = StoreTheme {
            id: s("id")?,
            name: s("name")?,
            owner: s("owner")?,
            description: s("description").unwrap_or_default(),
            version: n("version")? as u32,
            updated: s("updated").unwrap_or_default(),
            size: n("size")? as usize,
            sha256: s("sha256")?,
        };
        (valid_id(&theme.id) && (1..=MAX_ZIP).contains(&theme.size)).then_some(theme)
    };
    let mut out: Vec<_> = root
        .get("themes")?
        .as_array()?
        .iter()
        .filter_map(entry)
        .collect();
    out.sort_by(|a, b| {
        b.updated
            .cmp(&a.updated)
            .then_with(|| path::strcasecmp(&a.name, &b.name))
    });
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Available,
    Update,
    Installed,
    /// A folder with the same name that does not come from the store: it is
    /// never overwritten.
    Local,
    /// Position in the queue, from 1.
    Waiting(usize),
    /// Percentage.
    Downloading(u32),
    Failed,
}

pub fn status(t: &StoreTheme, installed: &[Theme], queue: &Queue) -> Status {
    if let Some(s) = queue.status(&t.id) {
        return s;
    }
    // The SD card is case-insensitive.
    match installed.iter().find(|i| i.id.eq_ignore_ascii_case(&t.id)) {
        None => Status::Available,
        Some(i) => match i.store_version {
            None => Status::Local,
            Some(v) if v < t.version => Status::Update,
            Some(_) => Status::Installed,
        },
    }
}

/// Downloads run one at a time, in order.
#[derive(Default)]
pub struct Queue {
    waiting: VecDeque<StoreTheme>,
    active: Option<(StoreTheme, usize)>,
    failed: Vec<String>,
}

impl Queue {
    pub fn status(&self, id: &str) -> Option<Status> {
        if let Some((t, got)) = self.active.as_ref().filter(|(t, _)| t.id == id) {
            return Some(Status::Downloading(
                (got * 100 / t.size.max(1)).min(100) as u32
            ));
        }
        if let Some(i) = self.waiting.iter().position(|t| t.id == id) {
            return Some(Status::Waiting(i + 1));
        }
        self.failed
            .iter()
            .any(|f| f == id)
            .then_some(Status::Failed)
    }

    pub fn push(&mut self, t: StoreTheme) {
        self.failed.retain(|f| *f != t.id);
        if self.status(&t.id).is_none() {
            self.waiting.push_back(t);
        }
    }

    /// Removes a theme that is still waiting.
    pub fn remove(&mut self, id: &str) {
        self.waiting.retain(|t| t.id != id);
    }

    /// Next theme to download, if none is in progress.
    pub fn start_next(&mut self) -> Option<StoreTheme> {
        if self.active.is_some() {
            return None;
        }
        let t = self.waiting.pop_front()?;
        self.active = Some((t.clone(), 0));
        Some(t)
    }

    pub fn progress(&mut self, received: usize) {
        if let Some((_, got)) = &mut self.active {
            *got = received;
        }
    }

    /// The current download is over (installed, cancelled or failed).
    pub fn finish(&mut self, failed: bool) {
        if let Some((t, _)) = self.active.take() {
            if failed {
                self.failed.push(t.id);
            }
        }
    }

    pub fn active(&self) -> Option<&StoreTheme> {
        self.active.as_ref().map(|(t, _)| t)
    }

    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }
}

type Files = Vec<(String, Vec<u8>)>;

/// Reads a zip made by the store: only theme files, all in the `id` folder.
fn unzip(id: &str, zip: &[u8]) -> Option<Files> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(zip.get(i..i + 2)?.try_into().ok()?) as usize);
    let u32_at = |i: usize| Some(u32::from_le_bytes(zip.get(i..i + 4)?.try_into().ok()?));
    let mut files = Files::new();
    let mut left = MAX_ZIP;
    let mut i = 0;
    // Local headers follow each other, up to the central directory.
    while u32_at(i)? == 0x0403_4B50 {
        let (flags, method) = (u16_at(i + 6)?, u16_at(i + 8)?);
        let (crc, size) = (u32_at(i + 14)?, u32_at(i + 18)? as usize);
        let (name_len, extra_len) = (u16_at(i + 26)?, u16_at(i + 28)?);
        let start = i + 30 + name_len + extra_len;
        let name = std::str::from_utf8(zip.get(i + 30..i + 30 + name_len)?).ok()?;
        let name = name.strip_prefix(id)?.strip_prefix('/')?;
        let raw = zip.get(start..start.checked_add(size)?)?;
        // Encrypted, or sizes written after the data.
        let unsupported = flags & 0b1001 != 0;
        if unsupported || !FILES.contains(&name) || files.iter().any(|(n, _)| n == name) {
            return None;
        }
        let mut data = Vec::new();
        match method {
            0 => data.extend_from_slice(raw),
            8 => {
                flate2::read::DeflateDecoder::new(raw)
                    .take(left as u64 + 1)
                    .read_to_end(&mut data)
                    .ok()?;
            }
            _ => return None,
        }
        left = left.checked_sub(data.len())?;
        let mut sum = flate2::Crc::new();
        sum.update(&data);
        if sum.sum() != crc {
            return None;
        }
        files.push((name.to_string(), data));
        i = start + size;
    }
    Some(files)
}

/// Checks a downloaded zip and returns its files.
pub fn open_zip(t: &StoreTheme, zip: &[u8]) -> Option<Files> {
    // Also catches a zip newer or older than the index (GitHub's cache).
    let sha: String = Sha256::digest(zip)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if sha != t.sha256 {
        return None;
    }
    let files = unzip(&t.id, zip)?;
    let cfg = &files.iter().find(|(n, _)| n == "theme.cfg")?.1;
    theme::parse(std::str::from_utf8(cfg).ok()?, &t.id).ok()?;
    Some(files)
}

/// Version of a theme installed from the store.
pub fn installed_version(dir: &str) -> Option<u32> {
    let src = fs::read_to_string(path::join(dir, MARKER)).ok()?;
    match libconfig::parse(&src).ok()?.get("version")? {
        Value::Int(v) => u32::try_from(*v).ok(),
        _ => None,
    }
}

/// Writes a theme to `themes_dir`. Everything goes to a temporary folder first,
/// so a full SD card or a power cut does not break the installed version.
pub fn install(themes_dir: &str, t: &StoreTheme, files: &Files) -> std::io::Result<Theme> {
    let dir = path::join(themes_dir, &t.id);
    let tmp = path::join(themes_dir, &format!(".new-{}", t.id));
    let old = path::join(themes_dir, &format!(".old-{}", t.id));
    let exists = fs::metadata(&dir).is_ok();
    if exists && installed_version(&dir).is_none() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    let _ = fs::remove_dir_all(&tmp);
    let write = || {
        fs::create_dir(&tmp)?;
        for (name, data) in files {
            fs::write(path::join(&tmp, name), data)?;
        }
        fs::write(
            path::join(&tmp, MARKER),
            format!("version = {};\n", t.version),
        )?;
        if exists {
            let _ = fs::remove_dir_all(&old);
            fs::rename(&dir, &old)?;
        }
        fs::rename(&tmp, &dir).inspect_err(|_| {
            if exists {
                let _ = fs::rename(&old, &dir);
            }
        })
    };
    let result = write();
    if result.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    } else {
        let _ = fs::remove_dir_all(&old);
    }
    result?;
    theme::load(&dir).ok_or_else(|| std::io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::menu::tests::tempdir;

    /// Made by hbmenu-theme-db: a deflated `theme.cfg` and stored images.
    const ZIP: &[u8] = include_bytes!("testdata/retro.zip");

    fn retro(version: u32) -> StoreTheme {
        StoreTheme {
            id: "retro".into(),
            name: "Retro".into(),
            version,
            size: ZIP.len(),
            sha256: Sha256::digest(ZIP)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn index() {
        let t = |id: &str, size: u32, date: &str| {
            format!(
                r#"{{"id":"{id}","name":"N","owner":"o","version":2,"updated":"{date}","size":{size},"sha256":"x","more":[]}}"#
            )
        };
        let src = format!(
            r#"{{"schema":1,"themes":[{},{},{},{},{{}}]}}"#,
            t("a", 10, "2026-01-01"),
            t("../x", 10, ""),
            t("big", 99_999_999, ""),
            t("b", 10, "2026-02-01"),
        );
        let list = parse_index(&src).unwrap();
        let ids: Vec<_> = list.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["b", "a"]);
        assert_eq!(list[0].version, 2);
        assert!(parse_index(r#"{"schema":2,"themes":[]}"#).is_none());
        assert!(parse_index("404: Not Found").is_none());
    }

    #[test]
    fn queue_order() {
        let mut q = Queue::default();
        let t = |id: &str| StoreTheme {
            id: id.into(),
            size: 200,
            ..Default::default()
        };
        for id in ["a", "b", "c", "b"] {
            q.push(t(id));
        }
        assert_eq!(q.waiting(), 3);
        assert_eq!(q.start_next().unwrap().id, "a");
        assert!(q.start_next().is_none(), "one at a time");
        q.progress(50);
        assert_eq!(q.status("a"), Some(Status::Downloading(25)));
        assert_eq!(q.status("c"), Some(Status::Waiting(2)));
        q.remove("b");
        q.finish(true);
        assert_eq!(q.status("a"), Some(Status::Failed));
        q.push(t("a"));
        assert_eq!(q.start_next().unwrap().id, "c");
        q.finish(false);
        assert_eq!(q.status("c"), None);
        assert_eq!(q.start_next().unwrap().id, "a");
    }

    #[test]
    fn zip_checks() {
        let t = retro(1);
        let files = open_zip(&t, ZIP).unwrap();
        assert_eq!(files.len(), 4);
        assert!(open_zip(&t, &ZIP[..ZIP.len() - 1]).is_none(), "bad hash");
        assert!(unzip("other", ZIP).is_none(), "wrong folder");
        // Any damage must be an error, never a panic.
        for i in 0..ZIP.len() {
            let _ = unzip("retro", &ZIP[..i]);
        }
        let mut bad = ZIP.to_vec();
        for i in 0..400 {
            bad[i] ^= 0xFF;
            let _ = unzip("retro", &bad);
            bad[i] ^= 0xFF;
        }
    }

    #[test]
    fn install_and_update() {
        let root = tempdir("store");
        let root = root.to_str().unwrap();
        let files = open_zip(&retro(1), ZIP).unwrap();
        let queue = Queue::default();
        let scan = || theme::scan(root);
        assert_eq!(status(&retro(1), &scan(), &queue), Status::Available);

        let installed = install(root, &retro(1), &files).unwrap();
        assert_eq!(
            (installed.id.as_str(), installed.store_version),
            ("retro", Some(1))
        );
        assert_eq!(status(&retro(1), &scan(), &queue), Status::Installed);
        assert_eq!(status(&retro(2), &scan(), &queue), Status::Update);
        install(root, &retro(2), &files).unwrap();
        assert_eq!(scan()[0].store_version, Some(2));
        assert_eq!(fs::read_dir(root).unwrap().count(), 1, "no leftovers");

        // A hand-made theme is left alone.
        fs::remove_file(format!("{root}/retro/{MARKER}")).unwrap();
        assert_eq!(status(&retro(3), &scan(), &queue), Status::Local);
        assert!(install(root, &retro(3), &files).is_err());
        assert_eq!(scan().len(), 1);
    }
}
