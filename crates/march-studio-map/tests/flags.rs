//! Country flags for the hover card and legend, from a hand-made install
//! (the pack's map source names the files; no game files are copied).

use march_studio_map::flags::{FlagSource, Flags, decode_flag};
use std::sync::Arc;

fn install() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let flags = dir.path().join("gfx/flags/medium");
    std::fs::create_dir_all(&flags).unwrap();
    let mut img = image::RgbaImage::new(6, 4);
    for (x, _, p) in img.enumerate_pixels_mut() {
        *p = if x < 3 {
            image::Rgba([200, 0, 0, 255])
        } else {
            image::Rgba([0, 0, 200, 255])
        };
    }
    img.save_with_format(flags.join("AAA.tga"), image::ImageFormat::Tga)
        .unwrap();
    // Not an image: skipped, and the country has no flag.
    std::fs::write(flags.join("BBB.tga"), b"not a tga").unwrap();
    dir
}

fn source(dir: &tempfile::TempDir) -> FlagSource {
    FlagSource {
        pack: Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap()),
        install: dir.path().to_owned(),
    }
}

#[test]
fn flag_is_decoded_from_the_install() {
    let dir = install();
    let img = source(&dir).image("AAA").expect("AAA's flag");
    assert_eq!((img.width, img.height), (6, 4));
    assert_eq!(&img.rgba[..4], &[200, 0, 0, 255]);
    let decoded = decode_flag(&dir.path().join("gfx/flags/medium/AAA.tga")).unwrap();
    assert_eq!(decoded.rgba, img.rgba);
}

#[test]
fn flag_falls_back_to_none() {
    let dir = install();
    let src = source(&dir);
    assert!(src.image("BBB").is_none(), "undecodable file");
    assert!(src.image("CCC").is_none(), "no file");
    let ctx = egui::Context::default();
    let mut flags = Flags::new(Some(src));
    assert!(flags.get(&ctx, "AAA").is_some());
    assert!(flags.get(&ctx, "CCC").is_none());
    // Without a source (a view of a map loaded elsewhere): swatches.
    let mut none = Flags::default();
    assert!(!none.has_source());
    assert!(none.get(&ctx, "AAA").is_none());
}
