# Thèmes d'exemple

Copier les dossiers dans `sdmc:/config/3ds-hbmenu/themes/` (le dossier est créé
au premier lancement), puis toucher la clé à molette en bas à droite du menu.

| Dossier   | Nom           | Ce qu'il montre                                         |
|-----------|---------------|---------------------------------------------------------|
| `nuit`    | Nuit étoilée  | fonds en image, couleurs sombres, vague translucide      |
| `sakura`  | Sakura        | titre texte (japonais), bulles teintées en pétales       |
| `minimal` | Minimal       | aucune image, aucun effet, couleurs unies                |
| `retro`   | Rétro GB      | logo PNG pixel, palette 4 couleurs, effets coupés        |
| `ocean`   | Océan         | logo PNG, rayons de lumière, vague et bulles             |

## Format de `theme.cfg`

```
theme = {
  name = "Mon thème";
  author = "moi";
  description = "Une ligne affichée dans les paramètres";

  background_top = "top.png";       # PNG, 400×240 conseillé (étiré sinon)
  background_bottom = "bottom.png"; # PNG, 320×240 conseillé
  logo = "logo.png";                # PNG remplaçant « The Homebrew Launcher »
  title = "Mon launcher";           # sinon : texte à la place du logo
  show_logo = true;                 # false : ni logo ni titre

  colors = {                        # "#RRGGBB" ou "#RRGGBBAA"
    top_background = "#0084FF";     # sans image de fond
    bottom_background = "#42A3FF";
    wave_highlight = "#FFFFFF";     # crête de la vague
    wave_color = "#42A3FF";         # corps de la vague (alpha possible)
    bubble = "#FFFFFF";
    text = "#545454";               # texte des applis et panneaux
    hud_text = "#FFFFFF";           # heure, version, titre
    panel = "#FFFFFF80";            # panneaux (erreurs, paramètres)
    bar = "#FFFFFF60";              # barre du dossier courant
    entry = "#FFFFFF";              # teinte des bulles d'application
    entry_starred = "#FFFFD0";      # … des favoris
    selection = "#80808080";        # ombre de la sélection
  };

  effects = { wave = true; bubbles = true; logo_motion = true; clock = true; version = true; };
};
```

Tout est optionnel : une clé absente garde la valeur du thème d'origine.
Les images (PNG, 1024×1024 max) sont chargées depuis le dossier du thème.
Les effets coupés par le thème ne peuvent pas être réactivés dans les paramètres.

Régénérer les exemples : `python3 tools/gen_themes.py` (nécessite Pillow).
