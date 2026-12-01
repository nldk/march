//! Uncompressed Windows bitmaps: 24-bit (the province map) and 8-bit
//! indexed (height and river maps).

use crate::MapError;

/// An RGB image, rows top-down (row 0 is the top of the picture).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RgbImage {
    pub width: u32,
    pub height: u32,
    /// `width * height` pixels, row by row from the top.
    pub pixels: Vec<[u8; 3]>,
}

fn bad(msg: impl Into<String>) -> MapError {
    MapError::Bitmap(msg.into())
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn row_bytes(width: u32) -> usize {
    (width as usize * 3).div_ceil(4) * 4
}

/// Decodes an uncompressed 24-bit bitmap (bottom-up or top-down).
pub fn read_bmp(bytes: &[u8]) -> Result<RgbImage, MapError> {
    if bytes.len() < 54 || &bytes[..2] != b"BM" {
        return Err(bad("not a BMP file"));
    }
    let offset = u32_at(bytes, 10) as usize;
    let header = u32_at(bytes, 14);
    if header < 40 {
        return Err(bad(format!("unsupported header size {header}")));
    }
    let width = u32_at(bytes, 18) as i32;
    let height = u32_at(bytes, 22) as i32;
    let bits = u16_at(bytes, 28);
    let compression = u32_at(bytes, 30);
    if bits != 24 || compression != 0 {
        return Err(bad(format!(
            "only uncompressed 24-bit bitmaps are supported (found {bits}-bit, compression {compression})"
        )));
    }
    if width <= 0 || height == 0 {
        return Err(bad(format!("bad size {width} x {height}")));
    }
    let (width, top_down) = (width as u32, height < 0);
    let height = height.unsigned_abs();
    let row = row_bytes(width);
    let needed = offset + row * height as usize;
    if bytes.len() < needed {
        return Err(bad(format!(
            "file is truncated ({} of {needed} bytes)",
            bytes.len()
        )));
    }
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height as usize {
        let stored = if top_down { y } else { height as usize - 1 - y };
        let start = offset + stored * row;
        let data = &bytes[start..start + width as usize * 3];
        pixels.extend(data.as_chunks::<3>().0.iter().map(|p| [p[2], p[1], p[0]]));
    }
    Ok(RgbImage {
        width,
        height,
        pixels,
    })
}

/// Encodes an image as an uncompressed, bottom-up 24-bit bitmap.
pub fn write_bmp(img: &RgbImage) -> Vec<u8> {
    let row = row_bytes(img.width);
    let size = 54 + row * img.height as usize;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(img.width as i32).to_le_bytes());
    out.extend_from_slice(&(img.height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((row * img.height as usize) as u32).to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let pad = row - img.width as usize * 3;
    for y in (0..img.height as usize).rev() {
        let start = y * img.width as usize;
        for p in &img.pixels[start..start + img.width as usize] {
            out.extend_from_slice(&[p[2], p[1], p[0]]);
        }
        out.extend(std::iter::repeat_n(0u8, pad));
    }
    out
}

/// An 8-bit indexed image, rows top-down.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexedImage {
    pub width: u32,
    pub height: u32,
    /// Colour of each index (RGB).
    pub palette: Vec<[u8; 3]>,
    /// `width * height` indices, row by row from the top.
    pub pixels: Vec<u8>,
}

/// Decodes an uncompressed 8-bit indexed bitmap (bottom-up or top-down).
pub fn read_bmp8(bytes: &[u8]) -> Result<IndexedImage, MapError> {
    if bytes.len() < 54 || &bytes[..2] != b"BM" {
        return Err(bad("not a BMP file"));
    }
    let offset = u32_at(bytes, 10) as usize;
    let header = u32_at(bytes, 14) as usize;
    if header < 40 {
        return Err(bad(format!("unsupported header size {header}")));
    }
    let width = u32_at(bytes, 18) as i32;
    let height = u32_at(bytes, 22) as i32;
    let bits = u16_at(bytes, 28);
    let compression = u32_at(bytes, 30);
    if bits != 8 || compression != 0 {
        return Err(bad(format!(
            "only uncompressed 8-bit bitmaps are supported here (found {bits}-bit, compression {compression})"
        )));
    }
    if width <= 0 || height == 0 {
        return Err(bad(format!("bad size {width} x {height}")));
    }
    let colors = match u32_at(bytes, 46) {
        0 => 256,
        n => n.min(256) as usize,
    };
    let table = 14 + header;
    if bytes.len() < table + colors * 4 {
        return Err(bad("file is truncated (colour table)"));
    }
    let palette = (0..colors)
        .map(|i| {
            let b = &bytes[table + i * 4..table + i * 4 + 3];
            [b[2], b[1], b[0]]
        })
        .collect();
    let (width, top_down) = (width as u32, height < 0);
    let height = height.unsigned_abs();
    let row = (width as usize).div_ceil(4) * 4;
    let needed = offset + row * height as usize;
    if bytes.len() < needed {
        return Err(bad(format!(
            "file is truncated ({} of {needed} bytes)",
            bytes.len()
        )));
    }
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height as usize {
        let stored = if top_down { y } else { height as usize - 1 - y };
        let start = offset + stored * row;
        pixels.extend_from_slice(&bytes[start..start + width as usize]);
    }
    Ok(IndexedImage {
        width,
        height,
        palette,
        pixels,
    })
}

/// Encodes an 8-bit indexed, bottom-up bitmap (the palette is padded to
/// 256 colours).
pub fn write_bmp8(img: &IndexedImage) -> Vec<u8> {
    let row = (img.width as usize).div_ceil(4) * 4;
    let offset = 54 + 256 * 4;
    let size = offset + row * img.height as usize;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(img.width as i32).to_le_bytes());
    out.extend_from_slice(&(img.height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((row * img.height as usize) as u32).to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&256u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for i in 0..256 {
        let [r, g, b] = img.palette.get(i).copied().unwrap_or_default();
        out.extend_from_slice(&[b, g, r, 0]);
    }
    for y in (0..img.height as usize).rev() {
        let start = y * img.width as usize;
        out.extend_from_slice(&img.pixels[start..start + img.width as usize]);
        out.extend(std::iter::repeat_n(0u8, row - img.width as usize));
    }
    out
}
