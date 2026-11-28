//! Chaînes traduites (port de `language.c` / `text.c::textGetString`).

#[path = "lang_table.rs"]
mod table;

pub use table::{StrId, STRINGS, STR_COUNT};

/// Index de langue `CFG_LANGUAGE_EN`.
pub const LANG_EN: usize = 1;

/// Renvoie la chaîne `id` dans la langue `lang`, avec repli sur l'anglais.
pub fn get(lang: usize, id: StrId) -> &'static str {
    let row = &STRINGS[id as usize];
    row.get(lang)
        .copied()
        .flatten()
        .or(row[LANG_EN])
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_string_has_english() {
        for (i, row) in STRINGS.iter().enumerate() {
            assert!(row[LANG_EN].is_some(), "StrId #{i} sans anglais");
        }
    }

    #[test]
    fn fallback_to_english() {
        // Langue sans traduction (index 15, inutilisé) → anglais
        assert_eq!(get(15, StrId::NetSender), get(LANG_EN, StrId::NetSender));
        assert_eq!(get(2, StrId::Directory), "Dossier");
        assert_eq!(get(99, StrId::Directory), "Directory");
    }
}
