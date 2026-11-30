//! Flags: one source image per flag name → a TGA at every configured size.

use crate::icons::strip_extension;
use crate::tga::{TgaOrigin, encode_tga};
use crate::{BinaryFile, NameClaims, SourceImage, codes, decode_png, file_span, sorted};
use image::imageops::{self, FilterType};
use march_diagnostics::Diagnostic;

/// How flags are generated. Built by the game pack.
#[derive(Debug, Clone, PartialEq)]
pub struct FlagSpec {
    /// Output sizes. The **first** is the reference size: source images
    /// should have its aspect ratio (W1001 otherwise).
    pub sizes: Vec<FlagSize>,
    pub origin: TgaOrigin,
    /// Allowed relative aspect ratio difference before W1001, e.g. `0.02`.
    pub aspect_tolerance: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagSize {
    /// Output folder relative to the mod folder, no trailing `/`.
    pub dir: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FlagOutput {
    /// Per flag (sorted by source path) one file per size, in size order:
    /// `<dir>/<name>.tga`.
    pub files: Vec<BinaryFile>,
    /// Flag names (file stems: `BEL`, `BEL_fascism`), sorted by source path.
    pub flags: Vec<String>,
}

/// Converts flag images. The flag name is the file stem, kept verbatim
/// (the game looks flags up by tag and ideology); sub-folders are ignored.
/// Names must be `[A-Za-z0-9_]+` (E1004) and unique ignoring ASCII case,
/// since file systems may ignore case (E1002). Undecodable files: E1001.
/// Images are resized to each size exactly (Lanczos3), stretching if the
/// aspect ratio differs from the reference size (W1001).
pub fn build_flags(spec: &FlagSpec, images: &[SourceImage]) -> (FlagOutput, Vec<Diagnostic>) {
    let mut out = FlagOutput::default();
    let mut diags = Vec::new();
    let mut claims = NameClaims::default();

    for image in sorted(images) {
        let file_name = image.path.rsplit('/').next().unwrap_or(&image.path);
        let name = strip_extension(file_name);
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            diags.push(
                Diagnostic::error(
                    codes::BAD_FLAG_NAME,
                    format!("flag file name `{name}` may only use ASCII letters, digits and `_`"),
                    file_span(image.file),
                )
                .with_help("name flag files after the tag, e.g. `BEL.png` or `BEL_fascism.png`"),
            );
            continue;
        }
        let pixels = match decode_png(image) {
            Ok(pixels) => pixels,
            Err(d) => {
                diags.push(d);
                continue;
            }
        };
        if let Err(d) = claims.claim(&[&name.to_ascii_lowercase()], image) {
            diags.push(d);
            continue;
        }
        if let Some(reference) = spec.sizes.first() {
            let source = pixels.width() as f32 / pixels.height() as f32;
            let target = reference.width as f32 / reference.height as f32;
            if (source / target - 1.0).abs() > spec.aspect_tolerance {
                diags.push(
                    Diagnostic::warning(
                        codes::FLAG_ASPECT,
                        format!(
                            "flag `{}` is {}×{}, but flags are {}×{}; it will be stretched",
                            image.path,
                            pixels.width(),
                            pixels.height(),
                            reference.width,
                            reference.height
                        ),
                        file_span(image.file),
                    )
                    .with_help(format!(
                        "use an image with a {}:{} aspect ratio",
                        reference.width, reference.height
                    )),
                );
            }
        }
        for size in &spec.sizes {
            let resized = if pixels.dimensions() == (size.width, size.height) {
                pixels.clone()
            } else {
                imageops::resize(&pixels, size.width, size.height, FilterType::Lanczos3)
            };
            out.files.push(BinaryFile {
                path: format!("{}/{name}.tga", size.dir),
                bytes: encode_tga(&resized, spec.origin),
            });
        }
        out.flags.push(name.to_owned());
    }
    (out, diags)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::png;
    use image::ImageFormat;
    use march_diagnostics::{FileId, Severity};

    fn spec() -> FlagSpec {
        FlagSpec {
            sizes: vec![
                FlagSize {
                    dir: "gfx/flags".into(),
                    width: 82,
                    height: 52,
                },
                FlagSize {
                    dir: "gfx/flags/medium".into(),
                    width: 41,
                    height: 26,
                },
                FlagSize {
                    dir: "gfx/flags/small".into(),
                    width: 10,
                    height: 7,
                },
            ],
            origin: TgaOrigin::BottomLeft,
            aspect_tolerance: 0.02,
        }
    }

    fn image(path: &str, file: u32, w: u32, h: u32) -> SourceImage {
        SourceImage {
            path: path.into(),
            file: FileId(file),
            bytes: png(w, h),
        }
    }

    #[test]
    fn flag_sizes() {
        let (out, diags) = build_flags(&spec(), &[image("BEL_fascism.png", 1, 164, 104)]);
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(out.flags, ["BEL_fascism"]);
        let expected = [
            ("gfx/flags/BEL_fascism.tga", 82, 52),
            ("gfx/flags/medium/BEL_fascism.tga", 41, 26),
            ("gfx/flags/small/BEL_fascism.tga", 10, 7),
        ];
        assert_eq!(out.files.len(), 3);
        for (file, (path, w, h)) in out.files.iter().zip(expected) {
            assert_eq!(file.path, path);
            assert_eq!(file.bytes[2], 2);
            assert_eq!(file.bytes[16], 32);
            assert_eq!(file.bytes[17], 0x08);
            let img = image::load_from_memory_with_format(&file.bytes, ImageFormat::Tga).unwrap();
            assert_eq!((img.width(), img.height()), (w, h), "{path}");
        }
    }

    #[test]
    fn aspect_warning_w1001() {
        let (out, diags) = build_flags(&spec(), &[image("BEL.png", 1, 100, 100)]);
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].code, "W1001");
        assert_eq!(diags[0].severity, Severity::Warning);
        assert_eq!(out.files.len(), 3, "still generated");
    }

    #[test]
    fn no_warning_for_matching_aspect() {
        let (_, diags) = build_flags(&spec(), &[image("BEL.png", 1, 82, 52)]);
        assert!(diags.is_empty(), "{diags:?}");
    }

    #[test]
    fn bad_flag_name_e1004() {
        let (out, diags) = build_flags(&spec(), &[image("Belgïe flag.png", 1, 82, 52)]);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "E1004");
        assert!(out.files.is_empty());
    }

    #[test]
    fn flag_collision_e1002() {
        let images = [image("BEL.png", 1, 82, 52), image("x/bel.png", 2, 82, 52)];
        let (out, diags) = build_flags(&spec(), &images);
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].code, "E1002");
        assert_eq!(diags[0].primary.span.file, FileId(2));
        assert_eq!(out.flags, ["BEL"]);
    }
}
