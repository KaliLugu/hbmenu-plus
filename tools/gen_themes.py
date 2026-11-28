#!/usr/bin/env python3
"""Génère les thèmes d'exemple de hbc-rs dans themes/ (nécessite Pillow).

    python3 tools/gen_themes.py

Copier ensuite le contenu de themes/ dans sdmc:/config/3ds-hbmenu/themes/.
"""

import math
import os
import random
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "themes")
TOP, BOT = (400, 240), (320, 240)
FONT_DIRS = ["/usr/share/fonts/truetype/dejavu", "/usr/share/fonts/TTF", "/Library/Fonts"]


def font(name, size):
    for d in FONT_DIRS:
        p = os.path.join(d, name)
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()


def hexrgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in range(0, len(h), 2))


def gradient(size, top, bottom):
    w, h = size
    a, b = hexrgb(top), hexrgb(bottom)
    img = Image.new("RGB", size)
    d = ImageDraw.Draw(img)
    for y in range(h):
        t = y / (h - 1)
        d.line([(0, y), (w, y)], fill=tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3)))
    return img


def write_theme(tid, cfg, images):
    d = os.path.join(ROOT, tid)
    os.makedirs(d, exist_ok=True)
    for name, img in images.items():
        img.save(os.path.join(d, name), optimize=True)
    with open(os.path.join(d, "theme.cfg"), "w", encoding="utf-8") as f:
        f.write(cfg.strip() + "\n")
    print("thème", tid, ":", ", ".join(["theme.cfg"] + sorted(images)))


def cfg(meta, colors, effects, extra=""):
    lines = [f'  {k} = "{v}";' for k, v in meta.items()]
    if extra:
        lines.append(extra)
    lines.append("  colors = {")
    lines += [f'    {k} = "{v}";' for k, v in colors.items()]
    lines.append("  };")
    lines.append("  effects = { " + " ".join(f"{k} = {str(v).lower()};" for k, v in effects.items()) + " };")
    return "theme = {\n" + "\n".join(lines) + "\n};"


# --- Nuit étoilée ---------------------------------------------------------------

def nuit():
    rnd = random.Random(1)

    def sky(size, n, moon):
        img = gradient(size, "#070B24", "#2B1B55")
        glow = Image.new("RGBA", size, (0, 0, 0, 0))
        g = ImageDraw.Draw(glow)
        for _ in range(n):
            x, y = rnd.randrange(size[0]), rnd.randrange(size[1])
            b = rnd.randint(120, 255)
            r = rnd.choice([0, 0, 0, 1])
            g.ellipse([x - r, y - r, x + r, y + r], fill=(b, b, min(255, b + 30), 255))
        if moon:
            mx, my = 330, 62
            halo = Image.new("RGBA", size, (0, 0, 0, 0))
            ImageDraw.Draw(halo).ellipse([mx - 40, my - 40, mx + 40, my + 40], fill=(200, 210, 255, 90))
            glow = Image.alpha_composite(glow, halo.filter(ImageFilter.GaussianBlur(14)))
        out = Image.alpha_composite(img.convert("RGBA"), glow)
        if moon:
            # Croissant : disque moins un disque décalé, posé sur le halo
            mask = Image.new("L", size, 0)
            md = ImageDraw.Draw(mask)
            md.ellipse([mx - 20, my - 20, mx + 20, my + 20], fill=255)
            md.ellipse([mx - 11, my - 24, mx + 27, my + 14], fill=0)
            out.paste((245, 243, 225, 255), (0, 0), mask)
        return out.convert("RGB")

    top = sky(TOP, 170, True)
    bottom = sky(BOT, 90, False)
    write_theme(
        "nuit",
        cfg(
            {"name": "Nuit étoilée", "author": "hbc-rs", "description": "Ciel nocturne, lune et lucioles",
             "background_top": "top.png", "background_bottom": "bottom.png"},
            {"wave_highlight": "#C9D4FF", "wave_color": "#1C2252B0", "bubble": "#BFD0FF",
             "text": "#E6EAFF", "hud_text": "#FFFFFF", "panel": "#141A3CD8", "bar": "#141A3CC0",
             "entry": "#2E3672", "entry_starred": "#5B4FB5", "selection": "#00000080"},
            {"wave": True, "bubbles": True, "logo_motion": True, "clock": True, "version": True},
        ),
        {"top.png": top, "bottom.png": bottom},
    )


# --- Sakura -----------------------------------------------------------------------

def sakura():
    rnd = random.Random(2)

    def petals(img, n):
        layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
        for _ in range(n):
            p = Image.new("RGBA", (14, 14), (0, 0, 0, 0))
            c = rnd.choice([(255, 183, 213), (255, 158, 192), (255, 214, 230)])
            ImageDraw.Draw(p).ellipse([2, 4, 12, 10], fill=c + (rnd.randint(150, 230),))
            p = p.rotate(rnd.randrange(360), resample=Image.BICUBIC)
            layer.alpha_composite(p, (rnd.randrange(img.size[0] - 14), rnd.randrange(img.size[1] - 14)))
        return Image.alpha_composite(img.convert("RGBA"), layer)

    def branch(d, x0, y0, ang, length, width):
        if length < 8:
            for _ in range(3):
                r = rnd.randint(4, 7)
                cx, cy = x0 + rnd.randint(-6, 6), y0 + rnd.randint(-6, 6)
                d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=rnd.choice([(255, 183, 213), (255, 205, 225), (250, 150, 185)]))
            return
        x1, y1 = x0 + math.cos(ang) * length, y0 + math.sin(ang) * length
        d.line([(x0, y0), (x1, y1)], fill=(92, 52, 62), width=max(1, int(width)))
        for da in (-0.45, 0.4):
            branch(d, x1, y1, ang + da + rnd.uniform(-0.15, 0.15), length * 0.72, width * 0.7)

    top = gradient(TOP, "#FFE9F1", "#FFC4D8").convert("RGBA")
    d = ImageDraw.Draw(top)
    branch(d, 0, 18, 0.25, 55, 6)
    branch(d, 400, 30, math.pi - 0.3, 50, 6)
    top = petals(top, 40)
    bottom = petals(gradient(BOT, "#FFF4F8", "#FFE1EC"), 30)
    write_theme(
        "sakura",
        cfg(
            {"name": "Sakura", "author": "hbc-rs", "description": "Cerisiers en fleurs, pétales en guise de bulles",
             "background_top": "top.png", "background_bottom": "bottom.png", "title": "桜 Sakura Launcher"},
            {"wave_highlight": "#FFFFFF", "wave_color": "#FF9EC0A0", "bubble": "#FFB7D5",
             "text": "#7A3A55", "hud_text": "#B0406A", "panel": "#FFFFFFB8", "bar": "#FFFFFFA8",
             "entry": "#FFF6FA", "entry_starred": "#FFD3E4", "selection": "#E07A9F80"},
            {"wave": True, "bubbles": True, "logo_motion": True, "clock": True, "version": True},
        ),
        {"top.png": top.convert("RGB"), "bottom.png": bottom.convert("RGB")},
    )


# --- Minimal ----------------------------------------------------------------------

def minimal():
    write_theme(
        "minimal",
        cfg(
            {"name": "Minimal", "author": "hbc-rs", "description": "Sombre et sobre, sans effets ni images",
             "title": "homebrew"},
            {"top_background": "#1C1C1E", "bottom_background": "#2C2C2E", "text": "#1C1C1E",
             "hud_text": "#E5E5EA", "panel": "#F2F2F7E6", "bar": "#E5E5EACC", "entry": "#E5E5EA",
             "entry_starred": "#FFD60A", "selection": "#00000066", "bubble": "#FFFFFF"},
            {"wave": False, "bubbles": False, "logo_motion": False, "clock": True, "version": False},
        ),
        {},
    )


# --- Rétro (Game Boy) ---------------------------------------------------------------

GB = ["#0F380F", "#306230", "#8BAC0F", "#9BBC0F"]


def retro():
    c = [hexrgb(x) for x in GB]

    def pixel_scene(size, scale):
        w, h = size[0] // scale, size[1] // scale
        img = Image.new("RGB", (w, h), c[3])
        d = ImageDraw.Draw(img)
        # Collines en escalier et soleil
        for x in range(w):
            hill = int(h * 0.72 + 6 * math.sin(x / 9.0) + 3 * math.sin(x / 3.7))
            d.line([(x, hill), (x, h)], fill=c[2])
            hill2 = int(h * 0.86 + 4 * math.sin(x / 6.0 + 1))
            d.line([(x, hill2), (x, h)], fill=c[1])
        d.rectangle([w - 26, 6, w - 14, 18], fill=c[2])
        for y in range(0, h, 2):  # trame
            for x in range((y // 2) % 2, w, 4):
                if img.getpixel((x, y)) == c[3]:
                    img.putpixel((x, y), c[2] if y < h * 0.3 else c[3])
        return img.resize(size, Image.NEAREST)

    def checker(size, cell):
        img = Image.new("RGB", size, c[3])
        d = ImageDraw.Draw(img)
        for y in range(0, size[1], cell):
            for x in range(0, size[0], cell):
                if (x // cell + y // cell) % 2:
                    d.rectangle([x, y, x + cell - 1, y + cell - 1], fill=c[2])
        return img

    # Logo pixel : texte rendu petit puis agrandi sans lissage
    f = font("DejaVuSansMono-Bold.ttf", 14)
    small = Image.new("RGBA", (110, 22), (0, 0, 0, 0))
    ImageDraw.Draw(small).text((2, 2), "HOMEBREW", font=f, fill=c[0] + (255,))
    small = small.crop(small.getbbox())
    # Ombre décalée de 2 px dans la teinte moyenne, texte par-dessus
    shadow = Image.new("RGBA", (small.width + 2, small.height + 2), (0, 0, 0, 0))
    shadow.paste(Image.new("RGBA", small.size, c[1] + (255,)), (2, 2), small)
    shadow.alpha_composite(small, (0, 0))
    logo = shadow.resize((shadow.width * 3, shadow.height * 3), Image.NEAREST)

    write_theme(
        "retro",
        cfg(
            {"name": "Rétro GB", "author": "hbc-rs", "description": "Quatre nuances de vert, façon console portable 1989",
             "background_top": "top.png", "background_bottom": "bottom.png", "logo": "logo.png"},
            {"text": GB[0], "hud_text": GB[0], "panel": GB[2] + "E6", "bar": GB[2] + "E6",
             "entry": GB[3], "entry_starred": GB[2], "selection": GB[1] + "99",
             "top_background": GB[3], "bottom_background": GB[3]},
            {"wave": False, "bubbles": False, "logo_motion": False, "clock": True, "version": True},
        ),
        {"top.png": pixel_scene(TOP, 4), "bottom.png": checker(BOT, 16), "logo.png": logo},
    )


# --- Océan ------------------------------------------------------------------------

def ocean():
    rnd = random.Random(5)

    def rays(img, n):
        layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
        d = ImageDraw.Draw(layer)
        for _ in range(n):
            x = rnd.randrange(-60, img.size[0])
            w = rnd.randint(14, 34)
            d.polygon([(x, 0), (x + w, 0), (x + w + 90, img.size[1]), (x + 60, img.size[1])], fill=(255, 255, 255, 26))
        return Image.alpha_composite(img.convert("RGBA"), layer.filter(ImageFilter.GaussianBlur(6)))

    top = rays(gradient(TOP, "#4FC3F7", "#0277BD"), 7)
    bottom = rays(gradient(BOT, "#0277BD", "#01325E"), 4)
    d = ImageDraw.Draw(bottom)
    # Sable et algues
    for x in range(0, BOT[0], 2):
        y = 222 + int(4 * math.sin(x / 17.0))
        d.line([(x, y), (x, 240)], fill=(214, 190, 140, 255))
    for x0 in (24, 70, 255, 296):
        pts = [(x0 + 6 * math.sin(i / 3.0), 226 - i * 4) for i in range(18)]
        d.line(pts, fill=(46, 125, 50, 255), width=4)

    f = font("DejaVuSans-Bold.ttf", 52)
    text = "Océan"
    box = ImageDraw.Draw(Image.new("RGBA", (1, 1))).textbbox((0, 0), text, font=f)
    w, h = box[2] - box[0] + 16, box[3] - box[1] + 16
    logo = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    ImageDraw.Draw(logo).text((8 - box[0], 8 - box[1]), text, font=f, fill=(255, 255, 255, 255),
                              stroke_width=4, stroke_fill=(1, 87, 155, 255))
    write_theme(
        "ocean",
        cfg(
            {"name": "Océan", "author": "hbc-rs", "description": "Sous la surface : rayons de lumière, sable et algues",
             "background_top": "top.png", "background_bottom": "bottom.png", "logo": "logo.png"},
            {"wave_highlight": "#E1F5FE", "wave_color": "#0288D180", "bubble": "#FFFFFF",
             "text": "#01395E", "hud_text": "#FFFFFF", "panel": "#E1F5FEC8", "bar": "#E1F5FEB0",
             "entry": "#E1F5FE", "entry_starred": "#B3E5FC", "selection": "#0277BD80"},
            {"wave": True, "bubbles": True, "logo_motion": True, "clock": True, "version": True},
        ),
        {"top.png": top.convert("RGB"), "bottom.png": bottom.convert("RGB"), "logo.png": logo},
    )


if __name__ == "__main__":
    os.makedirs(ROOT, exist_ok=True)
    for gen in (nuit, sakura, minimal, retro, ocean):
        gen()
    sys.exit(0)
