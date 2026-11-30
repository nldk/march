//! DirectDraw Surface (`.dds`) encoding.

use ddsfile::{D3DFormat, Dds, NewD3dParams};
use image::RgbaImage;

/// Pixel format of generated `.dds` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DdsFormat {
    /// Uncompressed 32-bit `A8R8G8B8` (bytes in memory: B, G, R, A), no
    /// mipmaps. Lossless and understood by every DirectX loader.
    Bgra8,
}

/// Encodes an image as a DDS file (128-byte header + top-down pixel rows).
pub fn encode_dds(img: &RgbaImage, format: DdsFormat) -> Vec<u8> {
    match format {
        DdsFormat::Bgra8 => {
            let mut dds = Dds::new_d3d(NewD3dParams {
                height: img.height(),
                width: img.width(),
                depth: None,
                format: D3DFormat::A8R8G8B8,
                mipmap_levels: None,
                caps2: None,
            })
            .expect("A8R8G8B8 is a supported uncompressed format");
            dds.data = img
                .pixels()
                .flat_map(|p| {
                    let [r, g, b, a] = p.0;
                    [b, g, r, a]
                })
                .collect();
            let mut out = Vec::with_capacity(128 + dds.data.len());
            dds.write(&mut out).expect("writing to a Vec cannot fail");
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    fn sample() -> RgbaImage {
        RgbaImage::from_fn(3, 2, |x, y| {
            image::Rgba([x as u8 * 80, y as u8 * 100, 7, 200 + x as u8])
        })
    }

    #[test]
    fn dds_header_fields() {
        let bytes = encode_dds(&sample(), DdsFormat::Bgra8);
        assert_eq!(&bytes[0..4], b"DDS ");
        assert_eq!(u32_at(&bytes, 4), 124, "header size");
        let flags = u32_at(&bytes, 8);
        assert_eq!(flags & 0x1007, 0x1007, "CAPS|HEIGHT|WIDTH|PIXELFORMAT");
        assert_eq!(u32_at(&bytes, 12), 2, "height");
        assert_eq!(u32_at(&bytes, 16), 3, "width");
        assert_eq!(u32_at(&bytes, 76), 32, "pixel format size");
        assert_eq!(
            u32_at(&bytes, 80) & 0x41,
            0x41,
            "DDPF_RGB | DDPF_ALPHAPIXELS"
        );
        assert_eq!(u32_at(&bytes, 80) & 0x4, 0, "not FourCC");
        assert_eq!(u32_at(&bytes, 88), 32, "bit count");
        assert_eq!(u32_at(&bytes, 92), 0x00FF_0000, "R mask");
        assert_eq!(u32_at(&bytes, 96), 0x0000_FF00, "G mask");
        assert_eq!(u32_at(&bytes, 100), 0x0000_00FF, "B mask");
        assert_eq!(u32_at(&bytes, 104), 0xFF00_0000, "A mask");
        assert_eq!(u32_at(&bytes, 108) & 0x1000, 0x1000, "DDSCAPS_TEXTURE");
        assert_eq!(bytes.len(), 128 + 3 * 2 * 4);
    }

    #[test]
    fn dds_pixels_round_trip() {
        let img = sample();
        let bytes = encode_dds(&img, DdsFormat::Bgra8);
        let data = &bytes[128..];
        for (i, px) in img.pixels().enumerate() {
            let [r, g, b, a] = px.0;
            assert_eq!(&data[i * 4..i * 4 + 4], &[b, g, r, a], "pixel {i}");
        }
    }
}
