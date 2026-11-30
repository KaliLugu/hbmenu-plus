//! Mises à jour : lecture de la dernière release GitHub et comparaison de versions.
//!
//! Le téléchargement et l'installation sont dans `platform::update`.

use super::json::{self, Json};

/// Dépôt GitHub interrogé.
pub const REPO: &str = "KaliLugu/hbmenu-plus";
/// Fichier attendu dans les assets de la release.
pub const ASSET: &str = "boot.3dsx";
/// Taille maximale acceptée pour l'asset.
pub const MAX_SIZE: usize = 8 * 1024 * 1024;

/// URL de l'API « dernière release » (ni brouillon, ni pré-version).
pub fn latest_release_url(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/releases/latest")
}

pub type Version = (u32, u32, u32);

/// `v1.2.3` ou `1.2.3` → `(1, 2, 3)`.
///
/// Tout suffixe est refusé : `v1.2.3-rc1`, et surtout les builds de
/// développement produits par `git describe` (`v1.2.3-4-gabc1234`).
pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim();
    let s = s.strip_prefix('v').unwrap_or(s);
    let mut parts = s.split('.');
    let mut num = || -> Option<u32> {
        let p = parts.next()?;
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse().ok()
    };
    let v = (num()?, num()?, num()?);
    parts.next().is_none().then_some(v)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    /// `browser_download_url` de l'asset.
    pub url: String,
    pub size: usize,
}

/// Lit la réponse de `releases/latest` et y cherche l'asset `asset`.
pub fn parse_release(src: &str, asset: &str) -> Option<Release> {
    let root = json::parse(src)?;
    let flag = |k: &str| root.get(k).and_then(Json::as_bool) == Some(true);
    if flag("draft") || flag("prerelease") {
        return None;
    }
    let tag = root.get("tag_name")?.as_str()?;
    let version = parse_version(tag)?;
    let a = root
        .get("assets")?
        .as_array()?
        .iter()
        .find(|a| a.get("name").and_then(Json::as_str) == Some(asset))?;
    let url = a.get("browser_download_url")?.as_str()?;
    if !url.starts_with("https://") {
        return None;
    }
    let size = a.get("size")?.as_f64()?;
    if !(1.0..=MAX_SIZE as f64).contains(&size) {
        return None;
    }
    Some(Release {
        tag: tag.to_string(),
        version,
        url: url.to_string(),
        size: size as usize,
    })
}

/// Release plus récente que `current`, si elle contient `boot.3dsx`.
///
/// Une version courante qui n'est pas un tag exact (build de développement)
/// n'est jamais mise à jour.
pub fn available(current: &str, src: &str) -> Option<Release> {
    let cur = parse_version(current)?;
    parse_release(src, ASSET).filter(|r| r.version > cur)
}

/// Le fichier téléchargé a la taille annoncée et l'en-tête d'un `.3dsx`.
pub fn valid_3dsx(bytes: &[u8], size: usize) -> bool {
    bytes.len() == size && bytes.starts_with(b"3DSX")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_json(tag: &str, assets: &str) -> String {
        let head = format!(r#""tag_name":"{tag}","draft":false,"prerelease":false"#);
        format!(r#"{{{head},"body":"notes \"x\"\n","assets":[{assets}]}}"#)
    }

    const BOOT: &str = concat!(
        r#"{"name":"boot.3dsx","size":808160,"browser_download_url":"#,
        r#""https://github.com/KaliLugu/hbmenu-plus/releases/download/v0.2.0/boot.3dsx"}"#
    );
    const THEMES: &str =
        r#"{"name":"themes.zip","size":10,"browser_download_url":"https://x.invalid/t.zip"}"#;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_version("12.3.45"), Some((12, 3, 45)));
        for bad in [
            "v0.1.0-3-gabc1234",
            "v0.1.0-dirty",
            "v1.0.0-rc1",
            "v1.0",
            "v1.0.0.1",
            "v1..0",
            "vx.y.z",
            "",
        ] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
        assert!(parse_version("v0.10.0") > parse_version("v0.9.9"));
    }

    #[test]
    fn release() {
        let src = release_json("v0.2.0", &format!("{THEMES},{BOOT}"));
        let r = parse_release(&src, ASSET).unwrap();
        assert_eq!(r.tag, "v0.2.0");
        assert_eq!(r.version, (0, 2, 0));
        assert_eq!(r.size, 808160);
        assert!(r.url.ends_with("/v0.2.0/boot.3dsx"));

        assert_eq!(available("v0.1.0", &src), Some(r.clone()));
        assert_eq!(available("v0.2.0", &src), None);
        assert_eq!(available("v0.3.0", &src), None);
        // Build de développement : pas de mise à jour
        assert_eq!(available("v0.1.0-2-gabcdef0", &src), None);
    }

    #[test]
    fn no_usable_release() {
        // Pas de release : l'API répond 404 avec ce corps
        let not_found = r#"{"message":"Not Found","status":"404"}"#;
        assert_eq!(available("v0.1.0", not_found), None);
        // Release sans boot.3dsx
        assert_eq!(available("v0.1.0", &release_json("v0.2.0", THEMES)), None);
        // Tag qui n'est pas une version
        assert_eq!(available("v0.1.0", &release_json("nightly", BOOT)), None);
        // Pré-version
        let pre = release_json("v0.2.0", BOOT).replace("prerelease\":false", "prerelease\":true");
        assert_eq!(available("v0.1.0", &pre), None);
        // URL non HTTPS
        let http = release_json("v0.2.0", &BOOT.replace("https://", "http://"));
        assert_eq!(available("v0.1.0", &http), None);
        assert_eq!(available("v0.1.0", "<html>"), None);
    }

    #[test]
    fn check_3dsx() {
        assert!(valid_3dsx(b"3DSX....", 8));
        assert!(!valid_3dsx(b"3DSX....", 9));
        assert!(!valid_3dsx(b"<html>..", 8));
    }
}
