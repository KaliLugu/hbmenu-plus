//! Images PNG des thèmes : décodage et conversion au format texture 3DS.

/// Image RGBA 8 bits, lignes de haut en bas.
pub struct Rgba {
    pub width: usize,
    pub height: usize,
    pub px: Vec<[u8; 4]>,
}

/// Plus grande dimension de texture acceptée par le GPU.
pub const MAX_TEX: usize = 1024;

pub fn decode_png(bytes: &[u8]) -> Option<Rgba> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().ok()?;
    // Before allocating: the header of a damaged file can announce any size.
    let (w, h) = reader.info().size();
    if w == 0 || h == 0 || w > MAX_TEX as u32 || h > MAX_TEX as u32 {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let row = &buf[y * info.line_size..];
        for x in 0..w {
            px.push(match info.color_type {
                png::ColorType::Rgba => {
                    [row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]]
                }
                png::ColorType::Rgb => [row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255],
                png::ColorType::GrayscaleAlpha => {
                    [row[x * 2], row[x * 2], row[x * 2], row[x * 2 + 1]]
                }
                png::ColorType::Grayscale => [row[x], row[x], row[x], 255],
                png::ColorType::Indexed => return None,
            });
        }
    }
    Some(Rgba {
        width: w,
        height: h,
        px,
    })
}

/// Taille de texture : puissance de 2, entre 8 et `MAX_TEX`.
pub fn tex_size(n: usize) -> usize {
    n.next_power_of_two().clamp(8, MAX_TEX)
}

/// Position d'un texel dans un bloc 8×8 (ordre de Morton du GPU 3DS).
pub fn morton(x: usize, y: usize) -> usize {
    (x & 1) | ((y & 1) << 1) | ((x & 2) << 1) | ((y & 2) << 2) | ((x & 4) << 2) | ((y & 4) << 3)
}

/// Convertit en texture RGBA8 tuilée `tw × th`. L'image est placée en haut à
/// gauche : la mémoire commence par le haut de la texture (v = 1), comme pour
/// les icônes SMDH. Texel = `0xRRGGBBAA`.
pub fn tile_rgba8(img: &Rgba, tw: usize, th: usize) -> Vec<u32> {
    let mut out = vec![0u32; tw * th];
    for y in 0..img.height.min(th) {
        for x in 0..img.width.min(tw) {
            let [r, g, b, a] = img.px[y * img.width + x];
            let tile = (y >> 3) * (tw >> 3) + (x >> 3);
            out[tile * 64 + morton(x & 7, y & 7)] =
                (u32::from(r) << 24) | (u32::from(g) << 16) | (u32::from(b) << 8) | u32::from(a);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(w: u32, h: u32, ct: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(ct);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(data).unwrap();
        out
    }

    #[test]
    fn decode_formats() {
        let img = decode_png(&encode(2, 1, png::ColorType::Rgb, &[255, 0, 0, 0, 0, 255])).unwrap();
        assert_eq!((img.width, img.height), (2, 1));
        assert_eq!(img.px, [[255, 0, 0, 255], [0, 0, 255, 255]]);
        let img = decode_png(&encode(1, 1, png::ColorType::GrayscaleAlpha, &[10, 20])).unwrap();
        assert_eq!(img.px, [[10, 10, 10, 20]]);
        assert!(decode_png(b"pas un png").is_none());
    }

    #[test]
    fn tiling() {
        assert_eq!(tex_size(400), 512);
        assert_eq!(tex_size(3), 8);
        assert_eq!(
            (morton(1, 0), morton(0, 1), morton(2, 0), morton(7, 7)),
            (1, 2, 4, 63)
        );
        let w = 16;
        let img = Rgba {
            width: w,
            height: 9,
            px: (0..w * 9).map(|i| [i as u8, 0, 0, 255]).collect(),
        };
        let t = tile_rgba8(&img, 16, 16);
        assert_eq!(t[0] >> 24, 0); // (0,0)
        assert_eq!(t[1] >> 24, 1); // (1,0)
        assert_eq!(t[2] >> 24, 16); // (0,1)
        assert_eq!(t[64] >> 24, 8); // (8,0) : deuxième bloc
        assert_eq!(t[128] >> 24, (8 * w) as u32 % 256); // (0,8) : deuxième rangée de blocs
        assert_eq!(t[0] & 0xFF, 255);
    }
}
