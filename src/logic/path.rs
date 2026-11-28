//! Utilitaires de chemins au format libctru (`sdmc:/dossier/fichier`).

/// Position du dernier `.` de la chaîne entière, comme `getExtension` en C
/// (qui regarde aussi dans les noms de dossiers).
fn last_dot(path: &str) -> Option<usize> {
    path.rfind('.')
}

/// Extension avec le point (`".3dsx"`), ou `""` s'il n'y en a pas.
pub fn extension(path: &str) -> &str {
    last_dot(path).map_or("", |i| &path[i..])
}

/// Remplace l'extension (point compris) par `new_ext`, ou l'ajoute.
pub fn with_extension(path: &str, new_ext: &str) -> String {
    let stem = last_dot(path).map_or(path, |i| &path[..i]);
    format!("{stem}{new_ext}")
}

/// Partie après le dernier `/` (nom du fichier).
pub fn basename(path: &str) -> &str {
    path.rfind('/').map_or(path, |i| &path[i + 1..])
}

/// Partie avant le dernier `/` (sans le `/`).
pub fn dirname(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

/// Joint un dossier et un nom sans doubler le séparateur.
pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Dossier parent, sans remonter au-dessus de la racine du périphérique
/// (`sdmc:/3ds` → `sdmc:/`, `sdmc:/` → `sdmc:/`).
pub fn parent(dir: &str) -> String {
    let root = match dir.find(":/") {
        Some(i) => &dir[..i + 2],
        None => "/",
    };
    let rest = dir.get(root.len()..).unwrap_or("").trim_matches('/');
    match rest.rfind('/') {
        Some(i) => format!("{root}{}", &rest[..i]),
        None => root.to_string(),
    }
}

/// Résout une cible de navigation (`".."` ou un chemin absolu).
pub fn resolve(current: &str, target: &str) -> String {
    if target == ".." {
        parent(current)
    } else {
        target.to_string()
    }
}

/// Comparaison insensible à la casse ASCII, comme `strcasecmp`.
pub fn strcasecmp(a: &str, b: &str) -> std::cmp::Ordering {
    let a = a.bytes().map(|c| c.to_ascii_lowercase());
    let b = b.bytes().map(|c| c.to_ascii_lowercase());
    a.cmp(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(extension("sdmc:/3ds/app.3dsx"), ".3dsx");
        assert_eq!(extension("noext"), "");
        assert_eq!(
            with_extension("sdmc:/3ds/app.3dsx", ".smdh"),
            "sdmc:/3ds/app.smdh"
        );
        assert_eq!(basename("sdmc:/3ds/app.3dsx"), "app.3dsx");
        assert_eq!(dirname("sdmc:/3ds/app.3dsx"), "sdmc:/3ds");
    }

    #[test]
    fn parents() {
        assert_eq!(parent("sdmc:/3ds/games"), "sdmc:/3ds");
        assert_eq!(parent("sdmc:/3ds"), "sdmc:/");
        assert_eq!(parent("sdmc:/"), "sdmc:/");
        assert_eq!(join("sdmc:/", "3ds"), "sdmc:/3ds");
        assert_eq!(join("sdmc:/3ds", "a.3dsx"), "sdmc:/3ds/a.3dsx");
        assert_eq!(resolve("sdmc:/3ds", ".."), "sdmc:/");
    }

    #[test]
    fn case_insensitive() {
        use std::cmp::Ordering::*;
        assert_eq!(strcasecmp("ABC", "abc"), Equal);
        assert_eq!(strcasecmp("abc", "abd"), Less);
        assert_eq!(strcasecmp(".3DSX", ".3dsx"), Equal);
    }
}
