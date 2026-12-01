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
    /// BC1 (`DXT1`): 8 bytes per 4 × 4 block, colour only (alpha is
    /// written as opaque). For opaque images.
    Dxt1,
    /// BC3 (`DXT5`): 16 bytes per 4 × 4 block, colour plus interpolated
    /// alpha. A quarter of [`DdsFormat::Bgra8`]'s size.
    Dxt5,
    /// [`DdsFormat::Dxt1`] when every pixel is opaque, else
    /// [`DdsFormat::Dxt5`].
    DxtAuto,
}

/// Encodes an image as a DDS file (128-byte header + top-down pixel rows,
/// or 4 × 4 blocks row by row for the compressed formats; no mipmaps).
/// Compressed sides need not be multiples of 4: edge blocks are padded.
pub fn encode_dds(img: &RgbaImage, format: DdsFormat) -> Vec<u8> {
    match format {
        DdsFormat::DxtAuto => {
            let opaque = img.pixels().all(|p| p.0[3] == 255);
            encode_dds(
                img,
                if opaque {
                    DdsFormat::Dxt1
                } else {
                    DdsFormat::Dxt5
                },
            )
        }
        DdsFormat::Dxt1 => compressed(img, D3DFormat::DXT1, texpresso::Format::Bc1),
        DdsFormat::Dxt5 => compressed(img, D3DFormat::DXT5, texpresso::Format::Bc3),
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

/// A block-compressed DDS file: header with `LINEARSIZE` (the size of the
/// block data) and FourCC, then the blocks from `texpresso`'s cluster fit.
fn compressed(img: &RgbaImage, d3d: D3DFormat, bc: texpresso::Format) -> Vec<u8> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut dds = Dds::new_d3d(NewD3dParams {
        height: img.height(),
        width: img.width(),
        depth: None,
        format: d3d,
        mipmap_levels: None,
        caps2: None,
    })
    .expect("DXT1/DXT5 are supported block formats");
    let mut blocks = vec![0u8; bc.compressed_size(w, h)];
    let params = texpresso::Params {
        // Icons are drawn alpha-blended: colour under transparent pixels
        // matters less.
        weigh_colour_by_alpha: true,
        ..texpresso::Params::default()
    };
    bc.compress(img.as_raw(), w, h, params, &mut blocks);
    dds.data = blocks;
    let mut out = Vec::with_capacity(128 + dds.data.len());
    dds.write(&mut out).expect("writing to a Vec cannot fail");
    out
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

    /// An icon-like image: a shaded disc with transparent corners.
    fn icon(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let (dx, dy) = (x as f32 - w as f32 / 2.0, y as f32 - h as f32 / 2.0);
            let inside = (dx * dx + dy * dy).sqrt() < w.min(h) as f32 / 2.5;
            image::Rgba([
                (40 + x * 2) as u8,
                (60 + y * 2) as u8,
                90,
                if inside { 255 } else { 0 },
            ])
        })
    }

    /// Decodes BC1/BC3 data with an independent decoder (`bcdec_rs`, a
    /// port of bcdec) into RGBA rows of `w` × `h`.
    fn decode(data: &[u8], w: u32, h: u32, bc3: bool) -> Vec<u8> {
        let (bw, bh) = (w.div_ceil(4) as usize, h.div_ceil(4) as usize);
        let block = if bc3 { 16 } else { 8 };
        assert_eq!(data.len(), bw * bh * block, "block data size");
        let pitch = bw * 4 * 4;
        let mut full = vec![0u8; pitch * bh * 4];
        for by in 0..bh {
            for bx in 0..bw {
                let src = &data[(by * bw + bx) * block..][..block];
                let dst = &mut full[by * 4 * pitch + bx * 16..];
                if bc3 {
                    bcdec_rs::bc3(src, dst, pitch);
                } else {
                    bcdec_rs::bc1(src, dst, pitch);
                }
            }
        }
        (0..h as usize)
            .flat_map(|y| full[y * pitch..][..w as usize * 4].to_vec())
            .collect()
    }

    /// Header of a compressed texture, as the game's own (1.20
    /// `gfx/interface/naval_deploy_button.dds`, DXT5 124 × 32: flags
    /// `0x81007`, linear size 3968, caps `0x1000`, no mipmaps).
    fn assert_compressed_header(bytes: &[u8], w: u32, h: u32, fourcc: &[u8; 4], block: u32) {
        assert_eq!(&bytes[0..4], b"DDS ");
        assert_eq!(u32_at(bytes, 4), 124, "header size");
        let flags = u32_at(bytes, 8);
        assert_eq!(flags & 0x1007, 0x1007, "CAPS|HEIGHT|WIDTH|PIXELFORMAT");
        assert_eq!(flags & 0x80000, 0x80000, "LINEARSIZE");
        assert_eq!(flags & 0x20000, 0, "no MIPMAPCOUNT");
        assert_eq!(u32_at(bytes, 12), h, "height");
        assert_eq!(u32_at(bytes, 16), w, "width");
        let linear = w.div_ceil(4) * h.div_ceil(4) * block;
        assert_eq!(u32_at(bytes, 20), linear, "linear size");
        assert_eq!(u32_at(bytes, 76), 32, "pixel format size");
        assert_eq!(u32_at(bytes, 80) & 0x4, 0x4, "DDPF_FOURCC");
        assert_eq!(&bytes[84..88], fourcc);
        assert_eq!(u32_at(bytes, 108) & 0x1000, 0x1000, "DDSCAPS_TEXTURE");
        assert_eq!(bytes.len(), 128 + linear as usize);
    }

    /// Alpha 0 and 255 survive exactly; colour of opaque pixels is close
    /// (block compression keeps 4 colours per 4 × 4 block): mean error at
    /// most `mean`, every channel within `max`.
    #[track_caller]
    fn assert_close(decoded: &[u8], img: &RgbaImage, mean: f64, max: u8) {
        let (mut sum, mut n) = (0u64, 0u64);
        for (i, px) in img.pixels().enumerate() {
            let got = &decoded[i * 4..i * 4 + 4];
            assert_eq!(got[3], px.0[3], "alpha of pixel {i}");
            if px.0[3] == 255 {
                for c in 0..3 {
                    let d = got[c].abs_diff(px.0[c]);
                    assert!(d <= max, "pixel {i} channel {c}: {got:?} vs {:?}", px.0);
                    sum += u64::from(d);
                    n += 1;
                }
            }
        }
        let avg = sum as f64 / n.max(1) as f64;
        assert!(avg <= mean, "mean colour error {avg}");
    }

    #[test]
    fn dxt5_header_and_blocks_decode() {
        // 45 × 45 like vanilla's DXT5 `gfx/interface/archipelago_icon.dds`:
        // sides that are not a multiple of 4 get padded blocks.
        for (w, h) in [(45, 45), (96, 84), (3, 2)] {
            let img = icon(w, h);
            let bytes = encode_dds(&img, DdsFormat::Dxt5);
            assert_compressed_header(&bytes, w, h, b"DXT5", 16);
            assert_close(&decode(&bytes[128..], w, h, true), &img, 4.0, 32);
        }
    }

    #[test]
    fn dxt1_for_opaque_images() {
        let img = RgbaImage::from_fn(40, 36, |x, y| {
            image::Rgba([(x * 6) as u8, (y * 7) as u8, 200, 255])
        });
        let bytes = encode_dds(&img, DdsFormat::Dxt1);
        assert_compressed_header(&bytes, 40, 36, b"DXT1", 8);
        assert_close(&decode(&bytes[128..], 40, 36, false), &img, 4.0, 32);
    }

    #[test]
    fn auto_picks_dxt1_when_opaque_else_dxt5() {
        let opaque = RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
        assert_eq!(&encode_dds(&opaque, DdsFormat::DxtAuto)[84..88], b"DXT1");
        let mut soft = opaque.clone();
        soft.put_pixel(3, 3, image::Rgba([10, 20, 30, 128]));
        assert_eq!(&encode_dds(&soft, DdsFormat::DxtAuto)[84..88], b"DXT5");
        // Much smaller than uncompressed (4 bytes a pixel): 1 byte for DXT5.
        let img = icon(96, 84);
        assert!(
            encode_dds(&img, DdsFormat::DxtAuto).len() * 3
                < encode_dds(&img, DdsFormat::Bgra8).len()
        );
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
