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

/// Chaînes ajoutées par hbc-rs (absentes de l'original), en anglais et en français.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ext {
    Settings,
    Theme,
    Wave,
    Bubbles,
    LogoMotion,
    Clock,
    On,
    Off,
    OffByTheme,
    DefaultTheme,
    By,
    SettingsHelp,
    AutoUpdate,
    /// `%s` : tag de la release.
    UpdateDownloading,
    UpdateInstalled,
    UpdateFailed,
    Themes,
    ChangeTheme,
    DownloadThemes,
    HubHelp,
    PickerHelp,
    /// `%s`: theme name.
    DeleteConfirm,
    InUse,
    StoreLoading,
    StoreEmpty,
    StoreError,
    RetryHelp,
    GetHelp,
    UpdateHelp,
    CancelHelp,
    UseHelp,
    Installed,
    UpdateAvailable,
    Waiting,
    Failed,
    /// `%s`: theme name.
    Downloading,
}

pub fn ext(lang: usize, id: Ext) -> &'static str {
    const LANG_FR: usize = 2;
    let fr = lang == LANG_FR;
    let pick = |french: &'static str, english: &'static str| if fr { french } else { english };
    match id {
        Ext::Settings => {
            if fr {
                "Paramètres"
            } else {
                "Settings"
            }
        }
        Ext::Theme => {
            if fr {
                "Thème"
            } else {
                "Theme"
            }
        }
        Ext::Wave => {
            if fr {
                "Vague"
            } else {
                "Wave"
            }
        }
        Ext::Bubbles => {
            if fr {
                "Bulles"
            } else {
                "Bubbles"
            }
        }
        Ext::LogoMotion => {
            if fr {
                "Animation du logo"
            } else {
                "Logo animation"
            }
        }
        Ext::Clock => {
            if fr {
                "Horloge"
            } else {
                "Clock"
            }
        }
        Ext::On => {
            if fr {
                "Oui"
            } else {
                "On"
            }
        }
        Ext::Off => {
            if fr {
                "Non"
            } else {
                "Off"
            }
        }
        Ext::OffByTheme => {
            if fr {
                "Non (thème)"
            } else {
                "Off (theme)"
            }
        }
        Ext::DefaultTheme => {
            if fr {
                "Par défaut"
            } else {
                "Default"
            }
        }
        Ext::By => {
            if fr {
                "par"
            } else {
                "by"
            }
        }
        Ext::SettingsHelp => {
            if fr {
                "\u{E006} Choisir   \u{E000} Modifier   \u{E001} Enregistrer"
            } else {
                "\u{E006} Select   \u{E000} Change   \u{E001} Save"
            }
        }
        Ext::AutoUpdate => {
            if fr {
                "Mises à jour auto"
            } else {
                "Auto updates"
            }
        }
        Ext::UpdateDownloading => {
            if fr {
                "Téléchargement de la mise à jour %s…"
            } else {
                "Downloading update %s…"
            }
        }
        Ext::UpdateInstalled => {
            if fr {
                "Mise à jour %s installée : redémarre le launcher"
            } else {
                "Update %s installed: restart the launcher"
            }
        }
        Ext::UpdateFailed => {
            if fr {
                "Échec de la mise à jour %s"
            } else {
                "Update %s failed"
            }
        }
        Ext::Themes => pick("Thèmes", "Themes"),
        Ext::ChangeTheme => pick("Changer de thème", "Change theme"),
        Ext::DownloadThemes => pick("Télécharger des thèmes", "Download themes"),
        Ext::HubHelp => pick(
            "\u{E000} Ouvrir   \u{E001} Retour",
            "\u{E000} Open   \u{E001} Back",
        ),
        Ext::PickerHelp => pick(
            "\u{E000} Utiliser   \u{E002} Supprimer   \u{E001} Retour",
            "\u{E000} Use   \u{E002} Delete   \u{E001} Back",
        ),
        Ext::DeleteConfirm => pick(
            "Supprimer « %s » ?   \u{E000} Oui   \u{E001} Non",
            "Delete \"%s\"?   \u{E000} Yes   \u{E001} No",
        ),
        Ext::InUse => pick("Utilisé", "In use"),
        Ext::StoreLoading => pick("Chargement du catalogue…", "Loading the catalog…"),
        Ext::StoreEmpty => pick("Aucun thème disponible", "No theme available"),
        Ext::StoreError => pick(
            "Catalogue inaccessible : vérifie le Wi-Fi",
            "Can't reach the catalog: check the Wi-Fi",
        ),
        Ext::RetryHelp => pick(
            "\u{E000} Réessayer   \u{E001} Retour",
            "\u{E000} Try again   \u{E001} Back",
        ),
        Ext::GetHelp => pick(
            "\u{E000} Télécharger   \u{E001} Retour",
            "\u{E000} Download   \u{E001} Back",
        ),
        Ext::UpdateHelp => pick(
            "\u{E000} Mettre à jour   \u{E001} Retour",
            "\u{E000} Update   \u{E001} Back",
        ),
        Ext::CancelHelp => pick(
            "\u{E000} Annuler le téléchargement   \u{E001} Retour",
            "\u{E000} Cancel the download   \u{E001} Back",
        ),
        Ext::UseHelp => pick(
            "\u{E000} Utiliser   \u{E001} Retour",
            "\u{E000} Use   \u{E001} Back",
        ),
        Ext::Installed => pick("Installé", "Installed"),
        Ext::UpdateAvailable => pick("Mise à jour", "Update"),
        Ext::Waiting => pick("En attente", "Waiting"),
        Ext::Failed => pick("Échec", "Failed"),
        Ext::Downloading => pick("Téléchargement : %s", "Downloading: %s"),
    }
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
