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
    pub fn load(theme: Theme, settings: &Settings) -> ActiveTheme {
        let img = |p: &Option<String>| p.as_deref().and_then(Sprite::load);
        ActiveTheme {
            effects: settings.effective(&theme.effects),
            bg_top: img(&theme.background_top),
            bg_bottom: img(&theme.background_bottom),
            logo: img(&theme.logo),
            theme,
        }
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
