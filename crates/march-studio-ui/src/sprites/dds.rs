//! DirectDraw Surface decoding for display: the first mip level of 2D
//! textures in the formats Paradox games ship — uncompressed (any channel
//! masks, 8/16/24/32 bit), DXT1/BC1, DXT3/BC2, DXT5/BC3, and the same through
//! a DX10 header. Everything else is an error (callers show a placeholder).

/// Decoded straight-alpha RGBA8 pixels, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl DecodedImage {
    /// The left `1/frames` of the image (Paradox frame strips).
    pub fn first_frame(self, frames: u32) -> DecodedImage {
        if frames <= 1 || self.width < frames {
            return self;
        }
        let w = self.width / frames;
        let mut rgba = Vec::with_capacity((w * self.height * 4) as usize);
        for row in 0..self.height as usize {
            let start = row * self.width as usize * 4;
            rgba.extend_from_slice(&self.rgba[start..start + w as usize * 4]);
        }
        DecodedImage {
            width: w,
            height: self.height,
            rgba,
        }
    }
}

const MAX_SIDE: u32 = 16384;
const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_FOURCC: u32 = 0x4;
const DDPF_LUMINANCE: u32 = 0x20000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    Bc1,
    Bc2,
    Bc3,
}

#[derive(Debug, Clone, Copy)]
struct Masks {
    bits: u32,
    r: u32,
    g: u32,
    b: u32,
    a: u32,
    luminance: bool,
}

enum Format {
    Block(Block),
    Plain(Masks),
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*s)
}

/// Decodes a `.dds` file.
pub fn decode_dds(bytes: &[u8]) -> Result<DecodedImage, String> {
    if bytes.len() < 128 || &bytes[..4] != b"DDS " {
        return Err("not a DDS file".into());
    }
    let height = u32_at(bytes, 12);
    let width = u32_at(bytes, 16);
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(format!("unsupported size {width}×{height}"));
    }
    let pf_flags = u32_at(bytes, 80);
    let cc = u32_at(bytes, 84);
    let mut data_at = 128;
    let format = if pf_flags & DDPF_FOURCC != 0 {
        match cc {
            c if c == fourcc(b"DXT1") => Format::Block(Block::Bc1),
            c if c == fourcc(b"DXT2") || c == fourcc(b"DXT3") => Format::Block(Block::Bc2),
            c if c == fourcc(b"DXT4") || c == fourcc(b"DXT5") => Format::Block(Block::Bc3),
            c if c == fourcc(b"DX10") => {
                if bytes.len() < 148 {
                    return Err("truncated DX10 header".into());
                }
                data_at = 148;
                let argb = |r, g, b, a| {
                    Format::Plain(Masks {
                        bits: 32,
                        r,
                        g,
                        b,
                        a,
                        luminance: false,
                    })
                };
                match u32_at(bytes, 128) {
                    70..=72 => Format::Block(Block::Bc1),
                    73..=75 => Format::Block(Block::Bc2),
                    76..=78 => Format::Block(Block::Bc3),
                    27..=29 => argb(0xff, 0xff00, 0xff_0000, 0xff00_0000),
                    87 | 90 | 91 => argb(0xff_0000, 0xff00, 0xff, 0xff00_0000),
                    other => return Err(format!("unsupported DXGI format {other}")),
                }
            }
            other => {
                let s: String = other
                    .to_le_bytes()
                    .iter()
                    .map(|&b| if b.is_ascii_graphic() { b as char } else { '?' })
                    .collect();
                return Err(format!("unsupported DDS compression `{s}`"));
            }
        }
    } else {
        let bits = u32_at(bytes, 88);
        if !matches!(bits, 8 | 16 | 24 | 32) {
            return Err(format!("unsupported {bits}-bit DDS"));
        }
        Format::Plain(Masks {
            bits,
            r: u32_at(bytes, 92),
            g: u32_at(bytes, 96),
            b: u32_at(bytes, 100),
            a: if pf_flags & DDPF_ALPHAPIXELS != 0 || pf_flags & 0x2 != 0 {
                u32_at(bytes, 104)
            } else {
                0
            },
            luminance: pf_flags & DDPF_LUMINANCE != 0,
        })
    };
    let data = &bytes[data_at..];
    let rgba = match format {
        Format::Block(kind) => decode_blocks(data, width, height, kind)?,
        Format::Plain(m) => decode_plain(data, width, height, m)?,
    };
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn channel(v: u32, mask: u32) -> Option<u8> {
    if mask == 0 {
        return None;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    let x = (v & mask) >> shift;
    Some(((x as u64 * 255 + max as u64 / 2) / max as u64) as u8)
}

fn decode_plain(data: &[u8], width: u32, height: u32, m: Masks) -> Result<Vec<u8>, String> {
    let bpp = (m.bits / 8) as usize;
    let (w, h) = (width as usize, height as usize);
    if data.len() < w * h * bpp {
        return Err("truncated DDS data".into());
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for px in data[..w * h * bpp].chunks_exact(bpp) {
        let mut v = 0u32;
        for (i, b) in px.iter().enumerate() {
            v |= (*b as u32) << (8 * i);
        }
        let r = channel(v, m.r).unwrap_or(0);
        let (g, b) = if m.luminance {
            (r, r)
        } else {
            (channel(v, m.g).unwrap_or(0), channel(v, m.b).unwrap_or(0))
        };
        let a = channel(v, m.a).unwrap_or(255);
        out.extend_from_slice(&[r, g, b, a]);
    }
    Ok(out)
}

fn rgb565(c: u16) -> [u8; 3] {
    let r = ((c >> 11) & 0x1f) as u32;
    let g = ((c >> 5) & 0x3f) as u32;
    let b = (c & 0x1f) as u32;
    [
        ((r * 255 + 15) / 31) as u8,
        ((g * 255 + 31) / 63) as u8,
        ((b * 255 + 15) / 31) as u8,
    ]
}

fn mix(a: [u8; 3], b: [u8; 3], wa: u32, wb: u32) -> [u8; 3] {
    let f = |x: u8, y: u8| ((x as u32 * wa + y as u32 * wb) / (wa + wb)) as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

/// One 4×4 colour block → 16 RGBA pixels.
fn color_block(b: &[u8], four_colour_only: bool) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([b[0], b[1]]);
    let c1 = u16::from_le_bytes([b[2], b[3]]);
    let (p0, p1) = (rgb565(c0), rgb565(c1));
    let mut palette = [[0u8; 4]; 4];
    palette[0] = [p0[0], p0[1], p0[2], 255];
    palette[1] = [p1[0], p1[1], p1[2], 255];
    if c0 > c1 || four_colour_only {
        let a = mix(p0, p1, 2, 1);
        let c = mix(p0, p1, 1, 2);
        palette[2] = [a[0], a[1], a[2], 255];
        palette[3] = [c[0], c[1], c[2], 255];
    } else {
        let a = mix(p0, p1, 1, 1);
        palette[2] = [a[0], a[1], a[2], 255];
        palette[3] = [0, 0, 0, 0];
    }
    let idx = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    std::array::from_fn(|i| palette[((idx >> (2 * i)) & 3) as usize])
}

fn bc3_alpha(b: &[u8]) -> [u8; 16] {
    let (a0, a1) = (b[0] as u32, b[1] as u32);
    let mut table = [0u8; 8];
    table[0] = a0 as u8;
    table[1] = a1 as u8;
    if a0 > a1 {
        for i in 1..7u32 {
            table[i as usize + 1] = (((7 - i) * a0 + i * a1) / 7) as u8;
        }
    } else {
        for i in 1..5u32 {
            table[i as usize + 1] = (((5 - i) * a0 + i * a1) / 5) as u8;
        }
        table[6] = 0;
        table[7] = 255;
    }
    let mut bits = 0u64;
    for (i, v) in b[2..8].iter().enumerate() {
        bits |= (*v as u64) << (8 * i);
    }
    std::array::from_fn(|i| table[((bits >> (3 * i)) & 7) as usize])
}

fn bc2_alpha(b: &[u8]) -> [u8; 16] {
    std::array::from_fn(|i| {
        let nibble = (b[i / 2] >> ((i % 2) * 4)) & 0xf;
        nibble * 17
    })
}

fn decode_blocks(data: &[u8], width: u32, height: u32, kind: Block) -> Result<Vec<u8>, String> {
    let (w, h) = (width as usize, height as usize);
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    let block_size = if kind == Block::Bc1 { 8 } else { 16 };
    if data.len() < bw * bh * block_size {
        return Err("truncated DDS data".into());
    }
    let mut out = vec![0u8; w * h * 4];
    for by in 0..bh {
        for bx in 0..bw {
            let at = (by * bw + bx) * block_size;
            let block = &data[at..at + block_size];
            let pixels = match kind {
                Block::Bc1 => color_block(block, false),
                Block::Bc2 | Block::Bc3 => {
                    let alpha = if kind == Block::Bc2 {
                        bc2_alpha(&block[..8])
                    } else {
                        bc3_alpha(&block[..8])
                    };
                    let mut px = color_block(&block[8..], true);
                    for (p, a) in px.iter_mut().zip(alpha) {
                        p[3] = a;
                    }
                    px
                }
            };
            for (i, p) in pixels.iter().enumerate() {
                let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                if x < w && y < h {
                    let o = (y * w + x) * 4;
                    out[o..o + 4].copy_from_slice(p);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ddsfile::{D3DFormat, Dds, NewD3dParams};

    fn dds_with(format: D3DFormat, w: u32, h: u32, data: Vec<u8>) -> Vec<u8> {
        let mut dds = Dds::new_d3d(NewD3dParams {
            height: h,
            width: w,
            depth: None,
            format,
            mipmap_levels: None,
            caps2: None,
        })
        .unwrap();
        dds.data = data;
        let mut out = Vec::new();
        dds.write(&mut out).unwrap();
        out
    }

    fn px(img: &DecodedImage, x: u32, y: u32) -> [u8; 4] {
        let o = ((y * img.width + x) * 4) as usize;
        img.rgba[o..o + 4].try_into().unwrap()
    }

    #[test]
    fn bgra8_round_trip() {
        let mut src = image::RgbaImage::new(3, 2);
        src.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        src.put_pixel(2, 1, image::Rgba([10, 20, 30, 40]));
        let bytes = march_assets::dds::encode_dds(&src, march_assets::dds::DdsFormat::Bgra8);
        let img = decode_dds(&bytes).unwrap();
        assert_eq!((img.width, img.height), (3, 2));
        assert_eq!(img.rgba, src.into_raw());
    }

    #[test]
    fn dxt1_decodes_endpoint_colours() {
        // c0 = red (0xF800) > c1 = blue (0x001F): four-colour mode.
        // Indices: pixel 0 → 0 (red), pixel 1 → 1 (blue), pixel 2 → 2 (2/3 red).
        let block = vec![0x00, 0xF8, 0x1F, 0x00, 0b0010_0100, 0, 0, 0];
        let img = decode_dds(&dds_with(D3DFormat::DXT1, 4, 4, block)).unwrap();
        assert_eq!(px(&img, 0, 0), [255, 0, 0, 255]);
        assert_eq!(px(&img, 1, 0), [0, 0, 255, 255]);
        assert_eq!(px(&img, 2, 0), [170, 0, 85, 255]);
        assert_eq!(px(&img, 3, 3), [255, 0, 0, 255]);
    }

    #[test]
    fn dxt1_punch_through_alpha() {
        // c0 <= c1: three colours + transparent (index 3).
        let block = vec![0x1F, 0x00, 0x00, 0xF8, 0b11, 0, 0, 0];
        let img = decode_dds(&dds_with(D3DFormat::DXT1, 4, 4, block)).unwrap();
        assert_eq!(px(&img, 0, 0), [0, 0, 0, 0]);
        assert_eq!(px(&img, 1, 0), [0, 0, 255, 255]);
    }

    #[test]
    fn dxt5_interpolates_alpha() {
        // a0 = 255, a1 = 0 (8-alpha mode); pixel 0 index 0 → 255,
        // pixel 1 index 1 → 0, pixel 2 index 2 → (6*255)/7 = 218.
        let mut block = vec![255, 0];
        let bits: u64 = 1 << 3 | 2 << 6;
        block.extend_from_slice(&bits.to_le_bytes()[..6]);
        block.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]); // white
        let img = decode_dds(&dds_with(D3DFormat::DXT5, 4, 4, block)).unwrap();
        assert_eq!(px(&img, 0, 0), [255, 255, 255, 255]);
        assert_eq!(px(&img, 1, 0)[3], 0);
        assert_eq!(px(&img, 2, 0)[3], 218);
    }

    #[test]
    fn dxt3_explicit_alpha() {
        let mut block = vec![0x0F, 0, 0, 0, 0, 0, 0, 0x80];
        block.extend_from_slice(&[0x00, 0xF8, 0x00, 0xF8, 0, 0, 0, 0]);
        let img = decode_dds(&dds_with(D3DFormat::DXT3, 4, 4, block)).unwrap();
        assert_eq!(px(&img, 0, 0), [255, 0, 0, 255]);
        assert_eq!(px(&img, 1, 0)[3], 0);
        assert_eq!(px(&img, 3, 3)[3], 136);
    }

    #[test]
    fn non_multiple_of_four_sizes_decode() {
        let img = decode_dds(&dds_with(D3DFormat::DXT1, 5, 3, vec![0; 16])).unwrap();
        assert_eq!((img.width, img.height, img.rgba.len()), (5, 3, 60));
    }

    #[test]
    fn truncated_dds_is_an_error() {
        let full = dds_with(D3DFormat::DXT5, 8, 8, vec![0; 64]);
        assert!(decode_dds(&full).is_ok());
        assert!(decode_dds(&full[..full.len() - 1]).is_err());
        assert!(decode_dds(&full[..100]).is_err());
        assert!(decode_dds(b"not a dds at all").is_err());
        assert!(decode_dds(&[]).is_err());
    }

    #[test]
    fn unsupported_dx10_format_is_an_error() {
        let mut bytes = dds_with(D3DFormat::DXT1, 4, 4, vec![0; 8]);
        bytes[84..88].copy_from_slice(b"DX10");
        let mut ext = vec![0u8; 20];
        ext[..4].copy_from_slice(&98u32.to_le_bytes()); // BC7
        bytes.splice(128..128, ext);
        let err = decode_dds(&bytes).unwrap_err();
        assert!(err.contains("98"), "{err}");
        bytes[128..132].copy_from_slice(&71u32.to_le_bytes()); // BC1
        assert!(decode_dds(&bytes).is_ok());
    }

    #[test]
    fn first_frame_crops_the_strip() {
        let img = DecodedImage {
            width: 4,
            height: 1,
            rgba: (0..16).collect(),
        };
        let f = img.first_frame(2);
        assert_eq!((f.width, f.rgba), (2, (0..8).collect::<Vec<u8>>()));
    }
}
