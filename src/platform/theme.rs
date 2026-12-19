//! Thème actif : définition + textures chargées depuis la SD.

use super::gfx::{Gfx, Sprite};
use crate::logic::image;
use crate::logic::settings::Settings;
use crate::logic::theme::{Effects, Theme};

/// Image décodée et déjà dans l'ordre de la texture : la décoder prend du
/// temps, la transformer en texture (thread principal) presque pas.
pub struct Pixels {
    size: (usize, usize),
    tex: (usize, usize),
    tiles: Vec<u32>,
}

impl Pixels {
    fn load(path: &str) -> Option<Pixels> {
        let img = image::decode_png(&std::fs::read(path).ok()?)?;
        let tex = (image::tex_size(img.width), image::tex_size(img.height));
        let tiles = image::tile_rgba8(&img, tex.0, tex.1);
        Some(Pixels {
            size: (img.width, img.height),
            tex,
            tiles,
        })
    }
}

/// Fond du haut, fond du bas et logo d'un thème.
pub type Decoded = [Option<Pixels>; 3];

/// Lit et décode les images d'un thème (n'importe quel thread).
pub fn decode(t: &Theme) -> Decoded {
    [&t.background_top, &t.background_bottom, &t.logo].map(|p| p.as_deref().and_then(Pixels::load))
}

pub struct ActiveTheme {
    pub theme: Theme,
    /// Effets finaux (thème ET paramètres).
    pub effects: Effects,
    pub bg_top: Option<Sprite>,
    pub bg_bottom: Option<Sprite>,
    pub logo: Option<Sprite>,
}

impl ActiveTheme {
    /// Thème sans ses images : `upload` crée ensuite leurs textures.
    pub fn new(theme: Theme, settings: &Settings) -> ActiveTheme {
        ActiveTheme {
            effects: settings.effective(&theme.effects),
            bg_top: None,
            bg_bottom: None,
            logo: None,
            theme,
        }
    }

    /// Crée les textures manquantes. `false` si l'une d'elles n'a pas pu
    /// l'être faute de mémoire linéaire.
    pub fn upload(&mut self, images: &Decoded) -> bool {
        let mut ok = true;
        let slots = [&mut self.bg_top, &mut self.bg_bottom, &mut self.logo];
        for (px, slot) in images.iter().zip(slots) {
            if let (Some(p), None) = (px, &slot) {
                *slot = Sprite::from_tiles(p.size, p.tex, &p.tiles);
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
