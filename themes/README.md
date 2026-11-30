# Sample themes

Copy the folders to `sdmc:/config/3ds-hbmenu/themes/` (the folder is created
on first launch), then tap the wrench at the bottom right of the menu.

| Folder    | Name          | What it shows                                            |
|-----------|---------------|----------------------------------------------------------|
| `nuit`    | Nuit étoilée  | image backgrounds, dark colors, translucent wave         |
| `sakura`  | Sakura        | text title (Japanese), bubbles tinted as petals          |
| `minimal` | Minimal       | no image, no effect, flat colors                         |
| `retro`   | Rétro GB      | pixel PNG logo, 4-color palette, effects disabled        |
| `ocean`   | Océan         | PNG logo, light rays, wave and bubbles                   |

## `theme.cfg` format

```
theme = {
  name = "My theme";
  author = "me";
  description = "One line shown in the settings";

  background_top = "top.png";       # PNG, 400×240 recommended (stretched otherwise)
  background_bottom = "bottom.png"; # PNG, 320×240 recommended
  logo = "logo.png";                # PNG replacing "The Homebrew Launcher"
  title = "My launcher";            # otherwise: text instead of the logo
  show_logo = true;                 # false: neither logo nor title

  colors = {                        # "#RRGGBB" or "#RRGGBBAA"
    top_background = "#0084FF";     # without a background image
    bottom_background = "#42A3FF";
    wave_highlight = "#FFFFFF";     # wave crest
    wave_color = "#42A3FF";         # wave body (alpha allowed)
    bubble = "#FFFFFF";
    text = "#545454";               # app and panel text
    hud_text = "#FFFFFF";           # clock, version, title
    panel = "#FFFFFF80";            # panels (errors, settings)
    bar = "#FFFFFF60";              # current folder bar
    entry = "#FFFFFF";              # app bubble tint
    entry_starred = "#FFFFD0";      # … for favorites
    selection = "#80808080";        # selection shadow
  };

  effects = { wave = true; bubbles = true; logo_motion = true; clock = true; version = true; };
};
```

Everything is optional: a missing key keeps the default theme's value.
Images (PNG, 1024×1024 max) are loaded from the theme's folder.
Effects disabled by the theme cannot be re-enabled in the settings.

Regenerate the samples: `python3 tools/gen_themes.py` (requires Pillow).
