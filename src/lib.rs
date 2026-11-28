//! hbc-rs : réécriture en Rust du Homebrew Launcher 3DS (new-hbmenu).
//!
//! - [`logic`] : tout ce qui ne dépend pas de la console (parsing des formats,
//!   construction du menu, protocole 3dslink…). Compilé et testé sur PC.
//! - `platform` : le code 3DS (rendu citro3d, services système, UI), compilé
//!   uniquement pour `armv6k-nintendo-3ds`.

pub mod logic;

#[cfg(target_os = "horizon")]
pub mod platform;
