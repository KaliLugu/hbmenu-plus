//! Script de build :
//! - génère `images.rs` (index des sous-textures, dans l'ordre du `.t3s`) ;
//! - fixe `HBMENU_VERSION` (git describe, sinon version du paquet) ;
//! - pour la 3DS : compile les shaders PICA (picasso) et l'atlas d'images
//!   (tex3ds) dans `romfs/gfx/images.t3x`.
//!
//! Thème : variable `HBMENU_GFX` (dossier contenant `images.t3s`), défaut `gfx/default`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(cmd: &mut Command) {
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("impossible de lancer {:?} : {e}", cmd.get_program()));
    assert!(
        status.success(),
        "{:?} a échoué ({status})",
        cmd.get_program()
    );
}

fn image_names(t3s: &Path) -> Vec<String> {
    let src =
        fs::read_to_string(t3s).unwrap_or_else(|e| panic!("lecture de {} : {e}", t3s.display()));
    src.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('-') && !l.starts_with('#'))
        .map(|l| {
            Path::new(l)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .to_ascii_uppercase()
        })
        .collect()
}

fn version() -> String {
    let pkg = format!("v{}", env::var("CARGO_PKG_VERSION").unwrap());
    Command::new("git")
        .args(["describe", "--tags", "--match", "v[0-9]*", "--abbrev=7"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(pkg)
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let gfx = env::var("HBMENU_GFX").unwrap_or_else(|_| "gfx/default".into());
    let gfx_dir = manifest.join(&gfx);
    let t3s = gfx_dir.join("images.t3s");

    println!("cargo:rerun-if-env-changed=HBMENU_GFX");
    println!("cargo:rerun-if-changed={}", gfx_dir.display());
    println!("cargo:rerun-if-changed=shaders");
    println!("cargo:rustc-env=HBMENU_VERSION={}", version());

    let mut images = String::from("// Généré par build.rs depuis images.t3s\n");
    for (i, name) in image_names(&t3s).iter().enumerate() {
        images.push_str(&format!("pub const {name}: usize = {i};\n"));
    }
    fs::write(out.join("images.rs"), images).unwrap();

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("horizon") {
        return;
    }

    let dkp = env::var("DEVKITPRO").expect("DEVKITPRO n'est pas défini");
    let tools = PathBuf::from(dkp).join("tools/bin");

    run(Command::new(tools.join("picasso"))
        .arg("-o")
        .arg(out.join("program.shbin"))
        .arg(manifest.join("shaders/drawing.pica"))
        .arg(manifest.join("shaders/wave.pica")));

    let romfs_gfx = manifest.join("romfs/gfx");
    fs::create_dir_all(&romfs_gfx).unwrap();
    run(Command::new(tools.join("tex3ds"))
        .current_dir(&gfx_dir)
        .arg("-i")
        .arg("images.t3s")
        .arg("-o")
        .arg(romfs_gfx.join("images.t3x")));
}
