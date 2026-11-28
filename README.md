# hbc-rs

Réécriture en Rust du Homebrew Launcher 3DS, portée depuis
[3ds-hbmenu](https://github.com/devkitPro/3ds-hbmenu) (dossier `../3ds-hbmenu`).
Même comportement, mêmes graphismes, mêmes traductions.

## Fonctionnalités portées

- Liste des `.3dsx` de `sdmc:/3ds/`, navigation dans les dossiers, fichiers cachés ignorés
- Bundles d'application (`Dossier/Dossier.3dsx` ou `Dossier/boot.3dsx`), SMDH intégré ou externe (`.smdh`, `icon.smdh`)
- Raccourcis XML `<shortcut>` (exécutable, arguments, icône, nom, description, auteur)
- Descripteurs (`<targets>`, `<services>`) et sélecteur de titre cible
- Associations de fichiers (`sdmc:/config/3ds-hbmenu/fileassoc/*.cfg`, format libconfig, `%f`)
- Favoris (SELECT, fichiers `.star`), tri favoris → dossiers → nom
- Netloader 3dslink (Y) et netsender vers une autre 3DS (X)
- Loaders Rosalina (`hb:ldr`) et *hax 2.x (bootloader, memmaps), retour HOME, redémarrage
- Rendu citro3d : vague, bulles, 3D stéréo, police système, icônes, défilement tactile et C-stick
- 12 langues (table générée depuis `language.c`)

## Paramètres et thèmes (ajouts de hbc-rs)

La clé à molette en bas à droite ouvre les paramètres : choix du thème (aperçu
immédiat) et activation de la vague, des bulles, de l'animation du logo et de
l'horloge. B enregistre dans `sdmc:/config/3ds-hbmenu/settings.cfg`.
START garde le comportement d'origine.

Les thèmes s'installent dans `sdmc:/config/3ds-hbmenu/themes/<dossier>/` :
un `theme.cfg` avec les couleurs, les images de fond PNG, le logo ou un titre
texte, et les effets. Le format complet est décrit dans
[`themes/README.md`](themes/README.md).

### Thèmes fournis

| Dossier   | Nom          | Ce qu'il montre                                     |
|-----------|--------------|-----------------------------------------------------|
| `nuit`    | Nuit étoilée | fonds en image, couleurs sombres, vague translucide |
| `sakura`  | Sakura       | titre texte (japonais), bulles teintées en pétales  |
| `minimal` | Minimal      | aucune image, aucun effet, couleurs unies           |
| `retro`   | Rétro GB     | logo PNG pixel, palette 4 couleurs, effets coupés   |
| `ocean`   | Océan        | logo PNG, rayons de lumière, vague et bulles        |

### Installer un thème

1. Lancer hbc-rs une première fois (il crée `sdmc:/config/3ds-hbmenu/themes/`).
2. Copier un ou plusieurs dossiers de `themes/` dans ce dossier de la SD
   (par exemple `sdmc:/config/3ds-hbmenu/themes/nuit/theme.cfg`).
3. Toucher la clé à molette, choisir le thème avec ◀ ▶, puis B pour enregistrer.

Pour créer son propre thème, partir d'un exemple : seul `theme.cfg` est
obligatoire, toute clé absente garde la valeur d'origine.

## Structure

```
src/
├── logic/      portable, testé sur PC (cargo test)
│   ├── menu.rs        scan d'un dossier, chargement des entrées, tri
│   ├── fileassoc.rs   associations de fichiers
│   ├── libconfig.rs   parseur libconfig minimal
│   ├── xml.rs         mini-DOM XML (remplace tinyxml2)
│   ├── shortcut.rs, descriptor.rs, memmap.rs, smdh.rs, tdsx.rs
│   ├── args.rs        tampon argv passé au homebrew
│   ├── netproto.rs    protocole 3dslink (zlib par blocs)
│   ├── theme.rs, settings.rs, image.rs   thèmes, paramètres, PNG → texture 3DS
│   ├── lang.rs, lang_table.rs (généré), cfmt.rs (format printf)
│   └── path.rs
└── platform/   3DS uniquement
    ├── gfx.rs, text.rs   citro3d, atlas d'images, police système
    ├── launch.rs         loaders Rosalina / *hax 2.x
    ├── net.rs            netloader / netsender
    ├── titles.rs, sys.rs, input.rs, worker.rs
    ├── theme.rs          thème actif (textures chargées depuis la SD)
    └── ui/               états : menu, fond, paramètres, erreur, reboot, sélecteur de titre, réseau
build.rs        shaders (picasso), atlas (tex3ds) → romfs/gfx/images.t3x, version
gfx/default/    images du thème (images.t3s)
shaders/        drawing.pica, wave.pica
themes/         thèmes installables d'exemple + documentation du format
tools/          scripts de génération (voir « Outils »)
```

Le thread principal gère l'affichage et les entrées. Les tâches longues (scan,
lancement, réseau) tournent sur un thread de travail, qui renvoie ses effets à
l'interface sous forme de closures appliquées à la trame suivante. Il n'y a pas
d'état global partagé sans verrou.

## Prérequis

- devkitPro avec `3ds-dev` (devkitARM, libctru, citro3d, picasso, tex3ds)
- Rust nightly (fixé par `rust-toolchain.toml`) et `cargo install cargo-3ds`
- clang (bindgen)

## Commandes

```sh
make          # build release, copie hbc-rs.3dsx / .elf / .smdh à la racine
make boot     # idem + boot.3dsx, à copier à la racine de la SD
make run      # build + envoi via 3dslink (netloader du hbmenu : touche Y)
make test     # tests de la logique portable, sur PC
make clean
```

Atlas d'icônes intégré au `.3dsx` (batterie, Wi-Fi, bulles…) :
`HBMENU_GFX=gfx/mon-atlas make` (dossier contenant un `images.t3s`). À ne pas
confondre avec les thèmes installables, chargés depuis la SD à l'exécution.

## Outils

| Script | Rôle | Dépendances |
|--------|------|-------------|
| `tools/gen_themes.py` | régénère les 5 thèmes d'exemple dans `themes/` (images PNG + `theme.cfg`) | Python 3, Pillow ; police DejaVu si disponible |
| `tools/gen_lang.py` | régénère `src/logic/lang_table.rs` depuis `language.c` / `language.h` de l'original | Python 3 |

```sh
pip install pillow
python3 tools/gen_themes.py
python3 tools/gen_lang.py ../3ds-hbmenu/source/language.c ../3ds-hbmenu/source/language.h > src/logic/lang_table.rs
```

`make test` vérifie aussi que chaque thème de `themes/` se charge et que ses PNG
se décodent.

## Différences avec l'original

Corrections de bugs du C, sans changement visible en usage normal :

- Bundle avec association de fichiers : le C ouvrait un pointeur NULL (`opendir(fileAssocEntry->path)`).
- Netloader : bloc zlib de plus de 16 Kio = dépassement de tampon en C ; refusé ici.
- Netloader : nom de fichier reçu avec `..` ou `/` en tête refusé (écriture hors de `sdmc:/3ds/`).
- Netloader : en cas d'échec d'ouverture des sockets, le C refermait aussitôt l'écran d'erreur.
- Netsender : l'IP saisie `192.168.001.010` est lue en décimal (le C pouvait l'interpréter en octal).
- Descriptions SMDH non tronquées (le C utilisait la longueur du nom).
- `sinf`/`cosf` approchés (`math-stubs.c`) remplacés par les fonctions standard.
- `lzss.s` n'est pas porté : il n'était appelé nulle part.

## Crédits

Code et graphismes d'origine : smea, fincs, GEMISIS, mtheall, WinterMute,
Fluto, Arkhandar, dotjasp et les traducteurs listés dans le README de
3ds-hbmenu. Le README d'origine autorise la réutilisation du code à condition
de créditer ses auteurs.
