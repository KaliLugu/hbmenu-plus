# hbc-rs

[![Downloads](https://img.shields.io/github/downloads/KaliLugu/hbmenu-plus/total?label=downloads)](https://github.com/KaliLugu/hbmenu-plus/releases)
[![Latest release](https://img.shields.io/github/v/release/KaliLugu/hbmenu-plus)](https://github.com/KaliLugu/hbmenu-plus/releases/latest)

A Rust rewrite of the 3DS Homebrew Launcher, ported from
[3ds-hbmenu](https://github.com/devkitPro/3ds-hbmenu) (folder `../3ds-hbmenu`).
Same behavior, same graphics, same translations.

## Ported features

- Lists the `.3dsx` files in `sdmc:/3ds/`, folder navigation, hidden files ignored
- Application bundles (`Folder/Folder.3dsx` or `Folder/boot.3dsx`), embedded or external SMDH (`.smdh`, `icon.smdh`)
- `<shortcut>` XML shortcuts (executable, arguments, icon, name, description, author)
- Descriptors (`<targets>`, `<services>`) and target title selector
- File associations (`sdmc:/config/3ds-hbmenu/fileassoc/*.cfg`, libconfig format, `%f`)
- Favorites (SELECT, `.star` files), sorted favorites → folders → name
- 3dslink netloader (Y) and netsender to another 3DS (X)
- Rosalina (`hb:ldr`) and *hax 2.x (bootloader, memmaps) loaders, return to HOME, reboot
- citro3d rendering: wave, bubbles, stereoscopic 3D, system font, icons, touch and C-stick scrolling
- 12 languages (table generated from `language.c`)

## Settings and themes (hbc-rs additions)

The wrench in the bottom-right corner opens the settings: the themes section,
and toggles for the wave, bubbles, logo animation, clock, and automatic
updates. B saves to `sdmc:/config/3ds-hbmenu/settings.cfg`. START keeps its
original behavior.

The themes section has two screens, both with thumbnails:

- **Change theme**: the installed themes. A uses one, X deletes it.
- **Download themes**: the [hbmenu-theme-db](https://github.com/KaliLugu/hbmenu-theme-db)
  store. A adds a theme to the download queue, cancels it, or uses it once
  installed. Downloads run in the background, even after leaving the settings;
  launching an app cancels them.

A theme installed from the store contains a `store.cfg` file with its version.
A folder without it is yours: the store never overwrites it.

Themes are installed in `sdmc:/config/3ds-hbmenu/themes/<folder>/`:
a `theme.cfg` with the colors, PNG background images, the logo or a text
title, and the effects. The full format is described in
[`themes/README.md`](themes/README.md).

### Bundled themes

| Folder    | Name         | What it showcases                                   |
|-----------|--------------|-----------------------------------------------------|
| `nuit`    | Nuit étoilée | image backgrounds, dark colors, translucent wave    |
| `sakura`  | Sakura       | text title (Japanese), petal-tinted bubbles         |
| `minimal` | Minimal      | no images, no effects, flat colors                  |
| `retro`   | Rétro GB     | pixel PNG logo, 4-color palette, effects disabled   |
| `ocean`   | Océan        | PNG logo, light rays, wave and bubbles              |

### Installing a theme by hand

1. Run hbc-rs once (it creates `sdmc:/config/3ds-hbmenu/themes/`).
2. Copy one or more folders from `themes/` into that folder on the SD card
   (for example `sdmc:/config/3ds-hbmenu/themes/nuit/theme.cfg`).
3. Tap the wrench, then Themes → Change theme.

To make your own theme, start from an example: only `theme.cfg` is
required, and any missing key keeps its original value.

## Automatic updates

At startup, if the "Auto updates" option is enabled (the default), a thread
queries `https://api.github.com/repos/KaliLugu/hbmenu-plus/releases/latest`:

- no Wi-Fi, no release, no `boot.3dsx` asset, or version not newer: nothing
  happens and nothing is displayed;
- otherwise `boot.3dsx` is downloaded, checked (advertised size, `3DSX`
  header), then replaces the running `.3dsx` (`argv[0]`, `sdmc:/boot.3dsx` by
  default). The old one is kept alongside as `.bak`. A banner on the top
  screen shows progress; the new version runs on the next launch.

Never updated: a development build (version `v1.2.3-4-gabc1234`, i.e. not
exactly on a tag) and a launch through 3dslink. The TLS certificate is not
verified (the console's store doesn't know GitHub's current authorities).

## Publishing a release

Releases are driven by [release-please](https://github.com/googleapis/release-please)
from [Conventional Commits](https://www.conventionalcommits.org/) on `master`:
`fix:` → patch, `feat:` → minor, `feat!:` / `BREAKING CHANGE:` → major
(`deps:` → patch, listed under "Dependencies"; `ci:`, `docs:`, `chore:`…
are hidden from the changelog and trigger no release on their own;
unprefixed commits are ignored).

1. Every push to `master` updates a `chore(master): release X.Y.Z` PR
   (version in `Cargo.toml`/`Cargo.lock` + `CHANGELOG.md`).
2. Merge that PR when you want to ship: the `vX.Y.Z` tag and the GitHub
   release are created.
3. `release.yml` then builds and attaches:

| File          | Purpose                                                             |
|---------------|---------------------------------------------------------------------|
| `boot.3dsx`   | **required**: the launcher, at the root of the SD card; the name the updater looks for |
| `themes.zip`  | example themes, to extract into `sdmc:/config/3ds-hbmenu/themes/`   |
| `hbc-rs.elf`  | symbols, to decode a crash address (`arm-none-eabi-addr2line`)      |

A pre-release ("pre-release" checkbox) is not offered to users.

Fallback without release-please: bump `version` in `Cargo.toml`, commit,
then `git tag vX.Y.Z && git push origin vX.Y.Z` also triggers `release.yml`
(then update `.release-please-manifest.json` too).

## Structure

```
src/
├── logic/      portable, tested on PC (cargo test)
│   ├── menu.rs        folder scan, entry loading, sorting
│   ├── fileassoc.rs   file associations
│   ├── libconfig.rs   minimal libconfig parser
│   ├── xml.rs         XML mini-DOM (replaces tinyxml2)
│   ├── shortcut.rs, descriptor.rs, memmap.rs, smdh.rs, tdsx.rs
│   ├── args.rs        argv buffer passed to the homebrew
│   ├── netproto.rs    3dslink protocol (chunked zlib)
│   ├── theme.rs, settings.rs, image.rs   themes, settings, PNG → 3DS texture
│   ├── store.rs, grid.rs, thumb.rs   theme store (index, queue, install), grid, thumbnails
│   ├── update.rs, json.rs   latest GitHub release, version comparison
│   ├── lang.rs, lang_table.rs (generated), cfmt.rs (printf formatting)
│   └── path.rs
└── platform/   3DS only
    ├── gfx.rs, text.rs   citro3d, image atlas, system font
    ├── launch.rs         Rosalina / *hax 2.x loaders
    ├── net.rs            netloader / netsender
    ├── soc.rs            shared `soc:U` session (curl + netloader)
    ├── titles.rs, sys.rs, input.rs, worker.rs
    ├── theme.rs          active theme (textures loaded from the SD card)
    ├── http.rs           HTTPS client (libcurl + mbedTLS)
    ├── store.rs          theme store threads (downloads, catalog and thumbnails)
    ├── update.rs         automatic update (download, replacement)
    └── ui/               states: menu, background, settings, error, reboot, title selector, network
build.rs        shaders (picasso), atlas (tex3ds) → romfs/gfx/images.t3x, version
gfx/default/    theme images (images.t3s)
shaders/        drawing.pica, wave.pica
themes/         example installable themes + format documentation
tools/          generation scripts (see "Tools")
```

The main thread handles rendering and input. Long-running tasks (scanning,
launching, networking) run on a worker thread, which sends its effects back
to the UI as closures applied on the next frame. There is no shared global
state without a lock.

## Requirements

- devkitPro with `3ds-dev` (devkitARM, libctru, citro3d, picasso, tex3ds) and `3ds-curl` (libcurl + mbedTLS, part of `3ds-portlibs`)
- Rust nightly (pinned by `rust-toolchain.toml`) and `cargo install cargo-3ds`
- clang (bindgen)

## Commands

```sh
make          # release build, copies hbc-rs.3dsx / .elf / .smdh to the root
make boot     # same + boot.3dsx, to copy to the root of the SD card
make run      # build + send via 3dslink (hbmenu netloader: Y button)
make test     # tests for the portable logic, on PC
make clean
```

Icon atlas embedded in the `.3dsx` (battery, Wi-Fi, bubbles…):
`HBMENU_GFX=gfx/my-atlas make` (a folder containing an `images.t3s`). Not to
be confused with installable themes, which are loaded from the SD card at
runtime.

## Tools

| Script | Purpose | Dependencies |
|--------|---------|--------------|
| `tools/gen_themes.py` | regenerates the 5 example themes in `themes/` (PNG images + `theme.cfg`) | Python 3, Pillow; DejaVu font if available |
| `tools/gen_lang.py` | regenerates `src/logic/lang_table.rs` from the original's `language.c` / `language.h` | Python 3 |

```sh
pip install pillow
python3 tools/gen_themes.py
python3 tools/gen_lang.py ../3ds-hbmenu/source/language.c ../3ds-hbmenu/source/language.h > src/logic/lang_table.rs
```

`make test` also checks that every theme in `themes/` loads and that its PNGs
decode.

## Differences from the original

Fixes for bugs in the C code, with no visible change in normal use:

- Bundle with a file association: the C code opened a NULL pointer (`opendir(fileAssocEntry->path)`).
- Netloader: a zlib chunk over 16 KiB caused a buffer overflow in C; rejected here.
- Netloader: a received filename containing `..` or starting with `/` is rejected (writing outside `sdmc:/3ds/`).
- Netloader: when opening the sockets failed, the C code closed the error screen immediately.
- Netsender: the entered IP `192.168.001.010` is parsed as decimal (the C code could interpret it as octal).
- SMDH descriptions are no longer truncated (the C code used the name's length).
- Approximate `sinf`/`cosf` (`math-stubs.c`) replaced by the standard functions.
- `lzss.s` is not ported: it was never called.

## Credits

Original code and graphics: smea, fincs, GEMISIS, mtheall, WinterMute,
Fluto, Arkhandar, dotjasp and the translators listed in the 3ds-hbmenu
README. The original README allows reusing the code as long as its authors
are credited.

## Star History

<a href="https://www.star-history.com/#kalilugu/hbmenu-plus&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=kalilugu/hbmenu-plus&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=kalilugu/hbmenu-plus&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=kalilugu/hbmenu-plus&type=date&legend=top-left" />
 </picture>
</a>
