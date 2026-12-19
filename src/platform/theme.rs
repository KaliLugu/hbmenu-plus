//! Thème actif : définition + textures chargées depuis la SD.

use super::gfx::{Gfx, Sprite};
use crate::logic::settings::Settings;
use crate::logic::theme::{Effects, Theme};

pub struct ActiveTheme {
    pub theme: Theme,
    /// Effets finaux (thème ET paramètres).
    pub effects: Effects,
    pub bg_top: Option<Sprite>,
    pub bg_bottom: Option<Sprite>,
    pub logo: Option<Sprite>,
}

impl ActiveTheme {
    /// Thème sans ses images : `load_images` les charge ensuite.
    pub fn new(theme: Theme, settings: &Settings) -> ActiveTheme {
        ActiveTheme {
            effects: settings.effective(&theme.effects),
            bg_top: None,
            bg_bottom: None,
            logo: None,
            theme,
        }
    }

    /// Charge les images manquantes. `false` si l'une d'elles n'a pas pu
    /// l'être (fichier illisible ou plus assez de mémoire pour la texture).
    pub fn load_images(&mut self) -> bool {
        let t = &self.theme;
        let mut ok = true;
        for (path, slot) in [
            (&t.background_top, &mut self.bg_top),
            (&t.background_bottom, &mut self.bg_bottom),
            (&t.logo, &mut self.logo),
        ] {
            if let (Some(p), None) = (path, &slot) {
                *slot = Sprite::load(p);
                ok &= slot.is_some();
            }
        }
        ok
    }

    /// Libère les textures une fois le GPU synchronisé.
    pub fn release(self, gfx: &mut Gfx) {
        for s in [self.bg_top, self.bg_bottom, self.logo]
            .into_iter()
            .flatten()
        {
            gfx.defer_drop(s.into_tex());
        }
    }
}
