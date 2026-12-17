//! Thumbnail of an installed theme: both screens at a quarter of their size,
//! drawn by the CPU so it can be done on a background thread. Texts are bars.
//!
//! Same look as the thumbnails of the store (`preview.rs` in hbmenu-theme-db).

use super::image::Rgba;
use super::theme::{Abgr, Theme};

pub const WIDTH: usize = 100;
pub const HEIGHT: usize = 120;
/// Side of the texture that holds it.
pub const TEX: usize = 128;

/// Average of the source pixels behind each pixel, weighted by alpha.
fn shrink(img: &Rgba, w: usize, h: usize) -> Rgba {
    let span = |i: usize, n: usize, max: usize| {
        let a = i * max / n;
        a..((i + 1) * max / n).max(a + 1)
    };
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut alpha, mut n) = ([0u32; 3], 0u32, 0u32);
            for j in span(y, h, img.height) {
                for i in span(x, w, img.width) {
                    let p = img.px[j * img.width + i].map(u32::from);
                    for k in 0..3 {
                        sum[k] += p[k] * p[3] / 255;
                    }
                    alpha += p[3];
                    n += 1;
                }
            }
            let c = |k: usize| (sum[k] * 255 / alpha.max(1)).min(255) as u8;
            px.push([c(0), c(1), c(2), (alpha / n) as u8]);
        }
    }
    Rgba {
        width: w,
        height: h,
        px,
    }
}

/// One screen inside the thumbnail.
struct Screen<'a> {
    out: &'a mut Rgba,
    x: usize,
    y: usize,
    w: i32,
    h: i32,
}

impl Screen<'_> {
    fn dot(&mut self, x: i32, y: i32, c: Abgr) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = (self.y + y as usize) * self.out.width + self.x + x as usize;
        let [r, g, b, a] = c.to_le_bytes();
        let d = &mut self.out.px[i];
        let mix = |s: u8, d: u8| {
            ((u32::from(s) * u32::from(a) + u32::from(d) * (255 - u32::from(a))) / 255) as u8
        };
        *d = [mix(r, d[0]), mix(g, d[1]), mix(b, d[2]), 255];
    }

    fn rect(&mut self, c: Abgr, x: i32, y: i32, w: i32, h: i32) {
        for j in y..y + h {
            for i in x..x + w {
                self.dot(i, j, c);
            }
        }
    }

    fn image(&mut self, img: &Rgba, x: i32, y: i32) {
        for (i, p) in img.px.iter().enumerate() {
            let (dx, dy) = ((i % img.width) as i32, (i / img.width) as i32);
            self.dot(x + dx, y + dy, u32::from_le_bytes(*p));
        }
    }

    fn background(&mut self, img: Option<&Rgba>, color: Abgr) {
        match img {
            Some(i) => self.image(&shrink(i, self.w as usize, self.h as usize), 0, 0),
            None => self.rect(color, 0, 0, self.w, self.h),
        }
    }
}

/// `images`: top background, bottom background and logo.
pub fn render(t: &Theme, images: [Option<Rgba>; 3]) -> Rgba {
    let [top, bottom, logo] = &images;
    let p = &t.palette;
    let mut out = Rgba {
        width: WIDTH,
        height: HEIGHT,
        px: vec![[0, 0, 0, 255]; WIDTH * HEIGHT],
    };

    let mut s = Screen {
        out: &mut out,
        x: 0,
        y: 0,
        w: 100,
        h: 60,
    };
    s.background(top.as_ref(), p.top_background);
    if t.effects.wave {
        for x in 0..100 {
            let k = x as f32 / 100.0 * core::f32::consts::TAU;
            let y = 30 + (2.8 * (k * 1.3 + 1.0).sin() + 1.2 * (k * 2.7).sin()).round() as i32;
            s.rect(p.wave_highlight, x, y, 1, 1);
            s.rect(p.wave_color, x, y + 1, 1, 60);
        }
    }
    if !t.hide_logo {
        match (logo, &t.title) {
            (Some(l), _) => {
                let (w, h) = ((l.width / 4).max(1), (l.height / 4).max(1));
                let small = shrink(l, w, h);
                s.image(&small, 50 - w as i32 / 2, 30 - h as i32 / 2);
            }
            (None, Some(title)) => {
                let w = (title.chars().count() as i32 * 7 / 2).clamp(4, 85);
                s.rect(p.hud_text, 50 - w / 2, 28, w, 4);
            }
            // "the homebrew launcher"
            (None, None) => {
                s.rect(0xFFFF_FFFF, 17, 19, 15, 3);
                s.rect(0xFFFF_FFFF, 17, 26, 66, 6);
                s.rect(0xFFFF_FFFF, 41, 36, 42, 3);
            }
        }
    }
    if t.effects.clock {
        s.rect(p.hud_text, 44, 2, 12, 2);
    }
    s.rect(p.bar, 0, 54, 100, 6);
    s.rect(p.text, 41, 56, 18, 2);

    let mut s = Screen {
        out: &mut out,
        x: 10,
        y: 60,
        w: 80,
        h: 60,
    };
    s.background(bottom.as_ref(), p.bottom_background);
    let mut y = 1;
    for i in 0..4 {
        // The first one is selected and starred.
        let (x, color) = if i == 0 {
            s.rect(p.selection, 1, y + 1, 73, 16);
            (1, p.entry_starred)
        } else {
            (2, p.entry)
        };
        s.rect(color, x, y, 73, 16);
        s.rect(0xFFC8_C8C8, x + 2, y + 2, 12, 12);
        s.rect(p.text, x + 17, y + 3, 24 + i * 4 % 9, 2);
        s.rect(p.text, x + 18, y + 7, 32 - i * 5 % 12, 1);
        y += if i == 0 { 18 } else { 17 };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: usize, height: usize, c: [u8; 4]) -> Rgba {
        Rgba {
            width,
            height,
            px: vec![c; width * height],
        }
    }

    #[test]
    fn colors_and_images() {
        let t = Theme::builtin("x");
        let out = render(&t, [None, None, None]);
        assert_eq!(out.px.len(), WIDTH * HEIGHT);
        assert_eq!(out.px[5 * WIDTH], [0x00, 0x84, 0xFF, 255]);
        assert_eq!(
            out.px[119 * WIDTH],
            [0, 0, 0, 255],
            "beside the bottom screen"
        );
        let imgs = [
            Some(plain(400, 240, [9, 8, 7, 255])),
            Some(plain(3, 2, [1, 2, 3, 255])),
            Some(plain(1024, 1, [0, 0, 0, 0])),
        ];
        let out = render(&t, imgs);
        assert_eq!(out.px[5 * WIDTH], [9, 8, 7, 255]);
        assert_eq!(out.px[61 * WIDTH + 88], [1, 2, 3, 255]);
    }
}
