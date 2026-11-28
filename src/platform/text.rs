//! Texte avec la police système (port de `text.c`).

use core::mem::zeroed;
use core::ptr::null_mut;

use citro3d_sys as c3d;
use ctru_sys as sys;

use super::gfx::{Gfx, TEX_PARAM_LINEAR_CLAMP};

/// Feuilles de glyphes de la police système. Les données appartiennent au
/// système : ces textures ne sont jamais libérées par citro3d.
pub struct Font {
    sheets: Vec<c3d::C3D_Tex>,
    scale: f32,
}

#[repr(C)]
struct RawTex {
    data: *mut core::ffi::c_void,
    fmt_size: u32,
    height: u16,
    width: u16,
    param: u32,
    border: u32,
    lod_param: u32,
}

impl Font {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Font {
        unsafe {
            let _ = sys::fontEnsureMapped();
            let gi = &*sys::fontGetGlyphInfo(null_mut());
            let mut sheets = Vec::with_capacity(gi.nSheets as usize);
            for i in 0..gi.nSheets as i32 {
                let mut t: c3d::C3D_Tex = zeroed();
                let rt = &mut *(&mut t as *mut c3d::C3D_Tex as *mut RawTex);
                rt.data = sys::fontGetGlyphSheetTex(null_mut(), i);
                rt.fmt_size = (gi.sheetFmt as u32 & 0xF) | (gi.sheetSize << 4);
                rt.width = gi.sheetWidth;
                rt.height = gi.sheetHeight;
                rt.param = TEX_PARAM_LINEAR_CLAMP;
                rt.border = 0;
                rt.lod_param = 0;
                sheets.push(t);
            }
            Font {
                sheets,
                scale: 30.0 / gi.cellHeight as f32,
            }
        }
    }
}

const GLYPH_POS_CALC_VTXCOORD: u32 = 1 << 0;
const GLYPH_POS_AT_BASELINE: u32 = 1 << 1;

impl Gfx {
    pub fn text_color(&mut self, color: u32) {
        self.with_text_color(color);
    }

    /// Largeur du texte (ligne la plus longue) à l'échelle 1.
    pub fn text_width(&self, text: &str) -> f32 {
        let mut width = 0.0f32;
        let mut max = 0.0f32;
        for c in text.chars() {
            if c == '\n' {
                max = max.max(width);
                width = 0.0;
                continue;
            }
            unsafe {
                let idx = sys::fontGlyphIndexFromCodePoint(null_mut(), c as u32);
                let cwi = sys::fontGetCharWidthInfo(null_mut(), idx);
                if !cwi.is_null() {
                    width += (*cwi).charWidth as f32;
                }
            }
        }
        self.font.scale * max.max(width)
    }

    pub fn text_draw(
        &mut self,
        mut x: f32,
        mut y: f32,
        sx: f32,
        sy: f32,
        baseline: bool,
        text: &str,
    ) {
        let first_x = x;
        let flags = GLYPH_POS_CALC_VTXCOORD | if baseline { GLYPH_POS_AT_BASELINE } else { 0 };
        let sx = sx * self.font.scale;
        let sy = sy * self.font.scale;
        let line_feed = unsafe { (*sys::fontGetInfo(null_mut())).lineFeed } as f32;
        for c in text.chars() {
            if c == '\n' {
                x = first_x;
                y += (sy * line_feed).ceil();
                continue;
            }
            let mut d: sys::fontGlyphPos_s = unsafe { zeroed() };
            unsafe {
                let idx = sys::fontGlyphIndexFromCodePoint(null_mut(), c as u32);
                sys::fontCalcGlyphPos(&mut d, null_mut(), idx, flags, sx, sy);
            }
            let Some(sheet) = self.font.sheets.get(d.sheetIndex as usize) else {
                continue;
            };
            // Le Vec n'est plus modifié après `Font::new` : adresses stables
            let sheet = sheet as *const c3d::C3D_Tex as *mut c3d::C3D_Tex;
            self.set_tex(sheet);
            let (v, t) = (d.vtxcoord, d.texcoord);
            self.strip(&[
                (x + v.left, y + v.bottom, t.left, t.bottom),
                (x + v.right, y + v.bottom, t.right, t.bottom),
                (x + v.left, y + v.top, t.left, t.top),
                (x + v.right, y + v.top, t.right, t.top),
            ]);
            x += d.xAdvance;
        }
    }

    /// Texte réduit pour tenir dans `[left, right]` ; `orientation` < 0 :
    /// gauche, 0 : centré, > 0 : droite.
    #[allow(clippy::too_many_arguments)]
    pub fn text_in_box(
        &mut self,
        text: &str,
        orientation: i32,
        sx: f32,
        sy: f32,
        baseline: f32,
        left: f32,
        right: f32,
    ) {
        let bwidth = right - left;
        let mut sx = sx;
        let mut twidth = sx * self.text_width(text);
        if twidth > bwidth {
            sx *= bwidth / twidth;
            twidth = bwidth;
        }
        let x = match orientation {
            o if o < 0 => left,
            o if o > 0 => (right - twidth).floor(),
            _ => left + ((bwidth - twidth) / 2.0).floor(),
        };
        self.text_draw(x, baseline, sx, sy, true, text);
    }
}
