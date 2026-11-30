//! Truevision TGA encoding: uncompressed 32-bit true colour.

use image::RgbaImage;

/// Where the first stored pixel row sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TgaOrigin {
    /// Rows stored bottom row first (descriptor `0x08`). The classic TGA
    /// default, written by most image editors.
    BottomLeft,
    /// Rows stored top row first (descriptor `0x28`).
    TopLeft,
}

/// Encodes an image as an uncompressed (type 2), 32 bits per pixel TGA with
/// 8 alpha bits, pixels as B, G, R, A. No image ID, colour map or footer.
pub fn encode_tga(img: &RgbaImage, origin: TgaOrigin) -> Vec<u8> {
    let (width, height) = img.dimensions();
    let width16 = u16::try_from(width).expect("TGA width fits in 16 bits");
    let height16 = u16::try_from(height).expect("TGA height fits in 16 bits");
    let mut out = Vec::with_capacity(18 + (width * height * 4) as usize);
    out.extend_from_slice(&[0, 0, 2]); // no ID, no colour map, uncompressed true colour
    out.extend_from_slice(&[0; 5]); // colour map spec
    out.extend_from_slice(&[0, 0, 0, 0]); // x and y origin
    out.extend_from_slice(&width16.to_le_bytes());
    out.extend_from_slice(&height16.to_le_bytes());
    out.push(32);
    out.push(match origin {
        TgaOrigin::BottomLeft => 0x08,
        TgaOrigin::TopLeft => 0x28,
    });
    let mut push_row = |y: u32| {
        for x in 0..width {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            out.extend_from_slice(&[b, g, r, a]);
        }
    };
    match origin {
        TgaOrigin::BottomLeft => (0..height).rev().for_each(&mut push_row),
        TgaOrigin::TopLeft => (0..height).for_each(&mut push_row),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba};

    fn sample() -> RgbaImage {
        RgbaImage::from_fn(3, 2, |x, y| {
            Rgba([x as u8 * 50, y as u8 * 90, 9, 100 + x as u8])
        })
    }

    #[test]
    fn tga_header_bottom_left() {
        let img = sample();
        let bytes = encode_tga(&img, TgaOrigin::BottomLeft);
        assert_eq!(bytes[0], 0, "no image ID");
        assert_eq!(bytes[1], 0, "no colour map");
        assert_eq!(bytes[2], 2, "uncompressed true colour");
        assert_eq!(&bytes[12..14], &3u16.to_le_bytes(), "width");
        assert_eq!(&bytes[14..16], &2u16.to_le_bytes(), "height");
        assert_eq!(bytes[16], 32, "bits per pixel");
        assert_eq!(bytes[17], 0x08, "8 alpha bits, bottom-left origin");
        assert_eq!(bytes.len(), 18 + 3 * 2 * 4);
        let [r, g, b, a] = img.get_pixel(0, 1).0;
        assert_eq!(
            &bytes[18..22],
            &[b, g, r, a],
            "first stored row is the bottom row"
        );
    }

    #[test]
    fn tga_decodes_with_image_crate() {
        let img = sample();
        for origin in [TgaOrigin::BottomLeft, TgaOrigin::TopLeft] {
            let bytes = encode_tga(&img, origin);
            let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::Tga)
                .unwrap()
                .into_rgba8();
            assert_eq!(decoded, img, "{origin:?}");
        }
    }
}
