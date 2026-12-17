//! Rendu citro3d : textures, atlas d'images, primitives (port de `drawing.c`).

use core::ffi::c_void;
use core::mem::{size_of, zeroed, ManuallyDrop};
use core::ptr::null_mut;

use citro3d_sys as c3d;
use ctru_sys as sys;

use super::sys::panic_break;
use super::text::Font;
use crate::logic::image;
use crate::logic::menu::IconSource;
use crate::logic::theme::Palette;

pub mod img {
    include!(concat!(env!("OUT_DIR"), "/images.rs"));
}

// ---------------------------------------------------------------------------
// Textures
// ---------------------------------------------------------------------------

/// Miroir de `C3D_Tex` (les unions et champs de bits rendent la version
/// bindgen peu pratique). Vérifié par l'assertion de taille ci-dessous.
#[repr(C)]
struct RawTex {
    data: *mut c_void,
    /// `fmt:4` (bits bas) + `size:28`.
    fmt_size: u32,
    height: u16,
    width: u16,
    param: u32,
    border: u32,
    lod_param: u32,
}
const _: () = assert!(size_of::<RawTex>() == size_of::<c3d::C3D_Tex>());

/// Miroir de `Tex3DS_SubTexture`.
#[repr(C)]
#[derive(Clone, Copy)]
struct SubTex {
    width: u16,
    height: u16,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

/// Miroir de `Tex3DS_Texture_s` (opaque dans les bindings).
#[repr(C)]
struct T3xHeader {
    num_sub: u16,
    width: u16,
    height: u16,
    format: u8,
    mipmap_levels: u8,
    sub: [SubTex; 1],
}

const GPU_RGB565: u32 = sys::GPU_RGB565 as u32;
const GPU_RGBA8: u32 = sys::GPU_RGBA8 as u32;
/// `GPU_TEXTURE_MAG_FILTER(GPU_LINEAR) | GPU_TEXTURE_MIN_FILTER(GPU_LINEAR)`, bords « clamp ».
pub const TEX_PARAM_LINEAR_CLAMP: u32 = (1 << 1) | (1 << 2);

/// Texture GPU possédée (libérée au `drop`). Boxée : citro3d garde son adresse.
pub struct Tex(Box<c3d::C3D_Tex>);

// Les textures sont créées/détruites depuis le thread principal ; le contenu
// est en mémoire linéaire accessible de tous les threads.
unsafe impl Send for Tex {}

impl Tex {
    pub fn new(width: u16, height: u16, fmt: u32) -> Option<Tex> {
        let mut t: Box<c3d::C3D_Tex> = Box::new(unsafe { zeroed() });
        let ok = unsafe { c3d::C3D_TexInit(&mut *t, width, height, fmt as _) };
        ok.then_some(Tex(t))
    }

    /// Importe un `.t3x`. Renvoie la texture et ses sous-textures.
    fn import_t3x(bytes: &[u8]) -> Option<(Tex, Vec<SubTex>)> {
        let mut t: Box<c3d::C3D_Tex> = Box::new(unsafe { zeroed() });
        let h = unsafe {
            c3d::Tex3DS_TextureImport(
                bytes.as_ptr().cast(),
                bytes.len(),
                &mut *t,
                null_mut(),
                false,
            )
        } as *mut T3xHeader;
        if h.is_null() {
            return None;
        }
        let subs = unsafe {
            let n = (*h).num_sub as usize;
            let first = core::ptr::addr_of!((*h).sub) as *const SubTex;
            core::slice::from_raw_parts(first, n).to_vec()
        };
        unsafe { super::sys::c_free(h.cast()) };
        Some((Tex(t), subs))
    }

    pub fn raw(&self) -> *mut c3d::C3D_Tex {
        &*self.0 as *const c3d::C3D_Tex as *mut c3d::C3D_Tex
    }

    fn rt(&self) -> &RawTex {
        unsafe { &*(self.raw() as *const RawTex) }
    }

    pub fn width(&self) -> u16 {
        self.rt().width
    }

    pub fn height(&self) -> u16 {
        self.rt().height
    }

    pub fn fmt(&self) -> u32 {
        self.rt().fmt_size & 0xF
    }

    /// Données 16 bits par pixel (RGB565).
    fn data_u16(&mut self) -> &mut [u16] {
        let n = self.width() as usize * self.height() as usize;
        unsafe { core::slice::from_raw_parts_mut(self.rt().data as *mut u16, n) }
    }

    /// Données 32 bits par pixel (RGBA8).
    fn data_u32(&mut self) -> &mut [u32] {
        let n = self.width() as usize * self.height() as usize;
        unsafe { core::slice::from_raw_parts_mut(self.rt().data as *mut u32, n) }
    }

    fn set_linear_filter(&mut self) {
        let rt = unsafe { &mut *(self.raw() as *mut RawTex) };
        rt.param |= TEX_PARAM_LINEAR_CLAMP;
    }

    fn flush(&self) {
        unsafe { c3d::C3D_TexFlush(self.raw()) };
    }
}

impl Drop for Tex {
    fn drop(&mut self) {
        unsafe { c3d::C3D_TexDelete(self.raw()) };
    }
}

/// Copie une icône 48×48 tuilée dans le bas d'une texture 64×64
/// (`src_stride` = 48 pour un SMDH, 64 pour une autre texture).
fn blit_48(dst: &mut [u16], src: &[u16], src_stride: usize) {
    let mut d = (64 - 48) * 64;
    let mut s = 0;
    for _ in (0..48).step_by(8) {
        let n = 48 * 8;
        if s + n > src.len() || d + n > dst.len() {
            break;
        }
        dst[d..d + n].copy_from_slice(&src[s..s + n]);
        s += src_stride * 8;
        d += 64 * 8;
    }
}

/// Crée la texture d'icône d'une entrée : premier candidat qui se charge.
pub fn load_icon(sources: &[IconSource]) -> Option<Tex> {
    sources.iter().find_map(|s| match s {
        IconSource::Smdh(px) => {
            let mut t = Tex::new(64, 64, GPU_RGB565)?;
            blit_48(t.data_u16(), px, 48);
            t.flush();
            Some(t)
        }
        IconSource::T3x(bytes) => {
            let (t, subs) = Tex::import_t3x(bytes)?;
            let s = subs.first()?;
            (s.width == 64 || s.height == 64).then_some(t)
        }
        IconSource::AssocT3x(bytes) => {
            let (mut src, _) = Tex::import_t3x(bytes)?;
            if src.fmt() != GPU_RGB565 || (src.width() != 64 && src.height() != 64) {
                return None;
            }
            let mut t = Tex::new(64, 64, GPU_RGB565)?;
            let src_px = src.data_u16().to_vec();
            blit_48(t.data_u16(), &src_px, 64);
            t.flush();
            Some(t)
        }
    })
}

/// Image PNG chargée en texture (fonds et logo des thèmes).
pub struct Sprite {
    tex: Tex,
    pub width: f32,
    pub height: f32,
    u1: f32,
    v0: f32,
}

impl Sprite {
    pub fn from_png(bytes: &[u8]) -> Option<Sprite> {
        let img = image::decode_png(bytes)?;
        let (tw, th) = (image::tex_size(img.width), image::tex_size(img.height));
        let tiles = image::tile_rgba8(&img, tw, th);
        Sprite::from_tiles((img.width, img.height), (tw, th), &tiles)
    }

    /// Uploads pixels already in texture order (`image::tile_rgba8`).
    pub fn from_tiles(
        (w, h): (usize, usize),
        (tw, th): (usize, usize),
        tiles: &[u32],
    ) -> Option<Sprite> {
        let mut tex = Tex::new(tw as u16, th as u16, GPU_RGBA8)?;
        let data = tex.data_u32();
        if data.len() != tiles.len() {
            return None;
        }
        data.copy_from_slice(tiles);
        tex.set_linear_filter();
        tex.flush();
        Some(Sprite {
            tex,
            width: w as f32,
            height: h as f32,
            u1: w as f32 / tw as f32,
            v0: 1.0 - h as f32 / th as f32,
        })
    }

    pub fn load(path: &str) -> Option<Sprite> {
        Sprite::from_png(&std::fs::read(path).ok()?)
    }

    pub fn into_tex(self) -> Tex {
        self.tex
    }
}

// ---------------------------------------------------------------------------
// Atlas d'images (romfs:/gfx/images.t3x)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
pub struct ImageInfo {
    pub width: f32,
    pub height: f32,
    tl: (f32, f32),
    tr: (f32, f32),
    bl: (f32, f32),
    br: (f32, f32),
}

impl ImageInfo {
    fn from_sub(s: &SubTex) -> Self {
        // Port des helpers Tex3DS_SubTexture* (gestion des sous-textures pivotées)
        let rotated = s.top < s.bottom;
        let (tl, tr, bl, br) = if !rotated {
            (
                (s.left, s.top),
                (s.right, s.top),
                (s.left, s.bottom),
                (s.right, s.bottom),
            )
        } else {
            // Sous-texture pivotée dans l'atlas : u et v sont échangés
            (
                (s.top, s.left),
                (s.top, s.right),
                (s.bottom, s.left),
                (s.bottom, s.right),
            )
        };
        Self {
            width: s.width as f32,
            height: s.height as f32,
            tl,
            tr,
            bl,
            br,
        }
    }
}

// ---------------------------------------------------------------------------
// Rendu
// ---------------------------------------------------------------------------

#[repr(C, align(4))]
struct Aligned<T: ?Sized>(T);
static PROGRAM_SHBIN: &Aligned<[u8]> =
    &Aligned(*include_bytes!(concat!(env!("OUT_DIR"), "/program.shbin")));

const MAX_VERTICES: usize = 8192;
/// `GX_TRANSFER_IN_FORMAT(RGBA8) | GX_TRANSFER_OUT_FORMAT(RGB8)`, sans flip ni mise à l'échelle.
const DISPLAY_TRANSFER_FLAGS: u32 = 1 << 12;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub tc: [f32; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DrawMode {
    Invalid,
    Drawing,
    Wave,
}

pub struct Gfx {
    dvlb: *mut sys::DVLB_s,
    draw_prog: Box<sys::shaderProgram_s>,
    wave_prog: Box<sys::shaderProgram_s>,
    u_projection: i32,
    u_gradient: i32,
    attr: Box<c3d::C3D_AttrInfo>,
    buf: Box<c3d::C3D_BufInfo>,
    targets: [*mut c3d::C3D_RenderTarget; 3],
    proj_top: Box<c3d::C3D_Mtx>,
    proj_bot: Box<c3d::C3D_Mtx>,
    mode: DrawMode,
    vbuf: *mut Vertex,
    vpos: usize,
    z: f32,
    cur_tex: *mut c3d::C3D_Tex,
    images: ManuallyDrop<Tex>,
    pub image_info: Vec<ImageInfo>,
    brightness: f32,
    brightness_fade: f32,
    drew: bool,
    last_frame: u32,
    /// Nombre de trames écoulées depuis la précédente (animation à 60 Hz).
    pub frames: u32,
    pub font: Font,
    /// Textures à libérer une fois le GPU synchronisé.
    graveyard: Vec<Tex>,
    pub busy_counter: f32,
    /// Couleurs du thème actif.
    pub pal: Palette,
}

impl Gfx {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Gfx {
        unsafe {
            sys::gfxInitDefault();
            sys::gfxSet3D(true);
            if !c3d::C3D_Init(c3d::C3D_DEFAULT_CMDBUF_SIZE as _) {
                panic_break();
            }

            // Programmes de shaders (drawing.pica + wave.pica dans un seul DVLB)
            let bin = &PROGRAM_SHBIN.0;
            let dvlb = sys::DVLB_ParseFile(bin.as_ptr() as *mut u32, bin.len() as u32);
            if dvlb.is_null() || (*dvlb).numDVLE < 2 {
                panic_break();
            }
            let mut draw_prog: Box<sys::shaderProgram_s> = Box::new(zeroed());
            let mut wave_prog: Box<sys::shaderProgram_s> = Box::new(zeroed());
            let _ = sys::shaderProgramInit(&mut *draw_prog);
            let _ = sys::shaderProgramSetVsh(&mut *draw_prog, (*dvlb).DVLE);
            let _ = sys::shaderProgramInit(&mut *wave_prog);
            let _ = sys::shaderProgramSetVsh(&mut *wave_prog, (*dvlb).DVLE.add(1));
            let u_projection = sys::shaderInstanceGetUniformLocation(
                draw_prog.vertexShader,
                c"projection".as_ptr(),
            ) as i32;
            let u_gradient =
                sys::shaderInstanceGetUniformLocation(wave_prog.vertexShader, c"gradient".as_ptr())
                    as i32;

            let vbuf = sys::linearAlloc(size_of::<Vertex>() * MAX_VERTICES) as *mut Vertex;
            if vbuf.is_null() {
                panic_break();
            }

            let mut attr: Box<c3d::C3D_AttrInfo> = Box::new(zeroed());
            c3d::AttrInfo_Init(&mut *attr);
            c3d::AttrInfo_AddLoader(&mut *attr, 0, sys::GPU_FLOAT as _, 3); // v0 = position
            c3d::AttrInfo_AddLoader(&mut *attr, 1, sys::GPU_FLOAT as _, 2); // v1 = texcoord

            let mut buf: Box<c3d::C3D_BufInfo> = Box::new(zeroed());
            c3d::BufInfo_Init(&mut *buf);
            c3d::BufInfo_Add(
                &mut *buf,
                vbuf as *const c_void,
                size_of::<Vertex>() as _,
                2,
                0x10,
            );

            let depth = c3d::C3D_DEPTHTYPE {
                __e: sys::GPU_RB_DEPTH16 as _,
            };
            let mk = |w, h| c3d::C3D_RenderTargetCreate(w, h, sys::GPU_RB_RGBA8 as _, depth);
            let targets = [mk(240, 400), mk(240, 400), mk(240, 320)];
            if targets.iter().any(|t| t.is_null()) {
                panic_break();
            }
            c3d::C3D_RenderTargetSetOutput(
                targets[0],
                sys::GFX_TOP,
                sys::GFX_LEFT,
                DISPLAY_TRANSFER_FLAGS,
            );
            c3d::C3D_RenderTargetSetOutput(
                targets[1],
                sys::GFX_TOP,
                sys::GFX_RIGHT,
                DISPLAY_TRANSFER_FLAGS,
            );
            c3d::C3D_RenderTargetSetOutput(
                targets[2],
                sys::GFX_BOTTOM,
                sys::GFX_LEFT,
                DISPLAY_TRANSFER_FLAGS,
            );

            let mut proj_top: Box<c3d::C3D_Mtx> = Box::new(zeroed());
            let mut proj_bot: Box<c3d::C3D_Mtx> = Box::new(zeroed());
            c3d::Mtx_OrthoTilt(&mut *proj_top, 0.0, 400.0, 240.0, 0.0, 0.0, 1.0, true);
            c3d::Mtx_OrthoTilt(&mut *proj_bot, 0.0, 320.0, 240.0, 0.0, 0.0, 1.0, true);

            let bytes = std::fs::read("romfs:/gfx/images.t3x").unwrap_or_else(|_| panic_break());
            let (images, subs) = Tex::import_t3x(&bytes).unwrap_or_else(|| panic_break());
            let image_info = subs.iter().map(ImageInfo::from_sub).collect();

            Gfx {
                dvlb,
                draw_prog,
                wave_prog,
                u_projection,
                u_gradient,
                attr,
                buf,
                targets,
                proj_top,
                proj_bot,
                mode: DrawMode::Invalid,
                vbuf,
                vpos: 0,
                z: 0.5,
                cur_tex: null_mut(),
                images: ManuallyDrop::new(images),
                image_info,
                brightness: 0.0,
                brightness_fade: 2.5 / 60.0,
                drew: false,
                last_frame: 0,
                frames: 1,
                font: Font::new(),
                graveyard: Vec::new(),
                busy_counter: 0.0,
                pal: Palette::default(),
            }
        }
    }

    pub fn image(&self, id: usize) -> ImageInfo {
        self.image_info.get(id).copied().unwrap_or_default()
    }

    /// Libère une texture plus tard, quand le GPU ne peut plus l'utiliser.
    pub fn defer_drop(&mut self, t: Tex) {
        self.graveyard.push(t);
    }

    pub fn set_fade(&mut self, fade: f32) {
        self.brightness_fade = fade;
        self.brightness = if fade > 0.0 { 0.0 } else { 1.0 };
    }

    pub fn enable_depth(&mut self, enable: bool) {
        let func = if enable {
            sys::GPU_GEQUAL
        } else {
            sys::GPU_ALWAYS
        };
        unsafe { c3d::C3D_DepthTest(enable, func as _, sys::GPU_WRITE_ALL as _) };
    }

    pub fn set_mode(&mut self, mode: DrawMode) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        unsafe {
            match mode {
                DrawMode::Drawing => c3d::C3D_BindProgram(&mut *self.draw_prog),
                DrawMode::Wave => c3d::C3D_BindProgram(&mut *self.wave_prog),
                DrawMode::Invalid => return,
            }
            c3d::C3D_SetAttrInfo(&mut *self.attr);
            c3d::C3D_SetBufInfo(&mut *self.buf);
        }
    }

    pub fn set_z(&mut self, z: f32) {
        self.z = z;
    }

    pub(crate) fn set_tex(&mut self, tex: *mut c3d::C3D_Tex) {
        if tex == self.cur_tex {
            return;
        }
        self.cur_tex = tex;
        unsafe { c3d::C3D_TexBind(0, tex) };
    }

    pub fn set_gradient(&mut self, which: i32, r: f32, g: f32, b: f32, a: f32) {
        unsafe {
            c3d::C3D_FVUnifSet(
                sys::GPU_VERTEX_SHADER as _,
                self.u_gradient + which,
                r,
                g,
                b,
                a,
            )
        };
    }

    fn texenv(&self) -> *mut c3d::C3D_TexEnv {
        unsafe { c3d::C3D_GetTexEnv(0) }
    }

    pub fn with_vertex_color(&mut self) {
        let env = self.texenv();
        unsafe {
            c3d::C3D_TexEnvSrc(env, 3 as _, sys::GPU_PRIMARY_COLOR as _, 0 as _, 0 as _);
            c3d::C3D_TexEnvFunc(env, 3 as _, sys::GPU_REPLACE as _);
        }
    }

    pub fn with_color(&mut self, color: u32) {
        let env = self.texenv();
        unsafe {
            c3d::C3D_TexEnvSrc(env, 3 as _, sys::GPU_CONSTANT as _, 0 as _, 0 as _);
            c3d::C3D_TexEnvFunc(env, 3 as _, sys::GPU_REPLACE as _);
            c3d::C3D_TexEnvColor(env, color);
        }
    }

    pub(crate) fn with_tex(&mut self, tex: *mut c3d::C3D_Tex, color: u32) {
        self.set_tex(tex);
        let env = self.texenv();
        unsafe {
            c3d::C3D_TexEnvSrc(
                env,
                3 as _,
                sys::GPU_TEXTURE0 as _,
                sys::GPU_CONSTANT as _,
                0 as _,
            );
            c3d::C3D_TexEnvFunc(env, 3 as _, sys::GPU_MODULATE as _);
            c3d::C3D_TexEnvColor(env, color);
        }
    }

    /// Couleur constante en RGB, alpha de la texture (rendu du texte).
    pub fn with_text_color(&mut self, color: u32) {
        let env = self.texenv();
        unsafe {
            c3d::C3D_TexEnvSrc(env, 1 as _, sys::GPU_CONSTANT as _, 0 as _, 0 as _);
            c3d::C3D_TexEnvSrc(
                env,
                2 as _,
                sys::GPU_TEXTURE0 as _,
                sys::GPU_CONSTANT as _,
                0 as _,
            );
            c3d::C3D_TexEnvFunc(env, 1 as _, sys::GPU_REPLACE as _);
            c3d::C3D_TexEnvFunc(env, 2 as _, sys::GPU_MODULATE as _);
            c3d::C3D_TexEnvColor(env, color);
        }
    }

    /// Ajoute des sommets (au Z courant) et les dessine en triangle strip.
    pub fn strip(&mut self, verts: &[(f32, f32, f32, f32)]) {
        if self.vpos + verts.len() > MAX_VERTICES {
            return;
        }
        let first = self.vpos;
        for &(x, y, u, v) in verts {
            unsafe {
                *self.vbuf.add(self.vpos) = Vertex {
                    pos: [x, y, self.z],
                    tc: [u, v],
                }
            };
            self.vpos += 1;
        }
        unsafe { c3d::C3D_DrawArrays(sys::GPU_TRIANGLE_STRIP as _, first as _, verts.len() as _) };
    }

    pub fn quad(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.strip(&[
            (x, y + h, 0.0, 0.0),
            (x + w, y + h, 0.75, 0.0),
            (x, y, 0.0, 0.75),
            (x + w, y, 0.75, 0.75),
        ]);
    }

    /// Dessine une image de thème étirée dans le rectangle donné.
    pub fn sprite_draw(&mut self, s: &Sprite, color: u32, x: f32, y: f32, w: f32, h: f32) {
        self.with_tex(s.tex.raw(), color);
        self.strip(&[
            (x, y + h, 0.0, s.v0),
            (x + w, y + h, s.u1, s.v0),
            (x, y, 0.0, 1.0),
            (x + w, y, s.u1, 1.0),
        ]);
    }

    pub fn image_draw(&mut self, id: usize, color: u32, x: f32, y: f32) {
        let p = self.image(id);
        let t = self.images.raw();
        self.with_tex(t, color);
        self.strip(&[
            (x, y + p.height, p.bl.0, p.bl.1),
            (x + p.width, y + p.height, p.br.0, p.br.1),
            (x, y, p.tl.0, p.tl.1),
            (x + p.width, y, p.tr.0, p.tr.1),
        ]);
    }

    pub fn wave(&mut self, points: &[f32], x: f32, width: f32, dy_top: f32, dy_bot: f32) {
        let n = points.len();
        let mut v = Vec::with_capacity(2 * n);
        for (i, &p) in points.iter().enumerate() {
            let px = x + width * i as f32 / (n - 1) as f32;
            v.push((px, p + dy_top, 0.0, 0.0));
            v.push((px, p + dy_bot, 1.0, 0.0));
        }
        self.strip(&v);
    }

    /// Voile de fondu (début/fin).
    pub fn fade_overlay(&mut self, width: f32, height: f32) {
        if self.brightness >= 1.0 {
            return;
        }
        let a = ((1.0 - self.brightness) * 255.0) as u32;
        self.with_color(a << 24);
        self.quad(0.0, 0.0, width, height);
    }

    pub fn set_projection_top(&mut self) {
        unsafe {
            c3d::C3D_FVUnifMtx4x4(
                sys::GPU_VERTEX_SHADER as _,
                self.u_projection,
                &*self.proj_top,
            )
        };
    }

    pub fn set_projection_bottom(&mut self) {
        unsafe {
            c3d::C3D_FVUnifMtx4x4(
                sys::GPU_VERTEX_SHADER as _,
                self.u_projection,
                &*self.proj_bot,
            )
        };
    }

    /// Début de trame : synchronisation, compteur de trames, fondu.
    pub fn begin_frame(&mut self) {
        unsafe { c3d::C3D_FrameBegin(c3d::C3D_FRAME_SYNCDRAW as _) };
        // Le GPU a fini la trame précédente : on peut libérer les textures
        self.graveyard.clear();
        let frame = unsafe { c3d::C3D_FrameCounter(0) };
        if self.drew {
            self.frames = frame.wrapping_sub(self.last_frame);
        } else {
            self.drew = true;
        }
        self.last_frame = frame;
        self.vpos = 0;

        self.brightness += self.brightness_fade * self.frames as f32;
        if self.brightness < 0.0 {
            self.brightness = 0.0;
            self.brightness_fade = 0.0;
        } else if self.brightness >= 1.0 {
            self.brightness = 1.0;
            self.brightness_fade = 0.0;
        }
    }

    /// 0 = haut gauche, 1 = haut droit, 2 = bas.
    pub fn draw_on(&mut self, target: usize) {
        unsafe { c3d::C3D_FrameDrawOn(self.targets[target]) };
    }

    pub fn end_frame(&mut self) {
        unsafe { c3d::C3D_FrameEnd(0) };
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        self.graveyard.clear();
        unsafe {
            let _ = sys::shaderProgramFree(&mut *self.wave_prog);
            let _ = sys::shaderProgramFree(&mut *self.draw_prog);
            sys::DVLB_Free(self.dvlb);
            sys::linearFree(self.vbuf.cast());
        }
        // L'atlas est libéré avant la fermeture de citro3d
        unsafe {
            ManuallyDrop::drop(&mut self.images);
            c3d::C3D_Fini();
            sys::gfxExit();
        }
    }
}
