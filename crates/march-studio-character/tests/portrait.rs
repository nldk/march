//! `portrait` of the character editor, against the HOI4 pack.

mod common;

use common::{EXAMPLE, read};
use march_edit::EditOp;
use march_gamepack::GamePack;
use march_studio_character::ops;
use march_studio_character::portrait::*;

/// A 1 × 1 PNG.
fn png() -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(1, 1, image::Rgba([200, 10, 10, 255]))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

#[test]
fn portrait_drop_copies_the_file_and_writes_the_reference() {
    let project = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let src = elsewhere.path().join("Léopold III.png");
    std::fs::write(&src, png()).unwrap();

    let key = import_png(project.path(), "portraits", &src).unwrap();
    assert_eq!(key, "Leopold_III");
    let copied = project.path().join("icons/portraits/Leopold_III.png");
    assert_eq!(std::fs::read(&copied).unwrap(), png());
    assert_eq!(mod_portraits(project.path(), "portraits"), ["Leopold_III"]);

    let m = read(EXAMPLE, "LeopoldIII");
    let op = ops::set_portrait(&m, "portrait", &key, Some("portrait_unknown"));
    assert_eq!(
        op,
        EditOp::SetField {
            decl: m.path.clone(),
            field: "portrait".into(),
            value: Some("Leopold_III".into()),
        }
    );
    // The card shows the copied PNG until a build makes the sprite.
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    assert_eq!(
        portrait_sprite(
            &key,
            project.path(),
            Some("portraits"),
            pack.visuals(),
            "character",
            "portrait"
        ),
        "icons/portraits/Leopold_III.png"
    );
    assert_eq!(
        portrait_sprite(
            "portrait_BEL_x",
            project.path(),
            Some("portraits"),
            pack.visuals(),
            "character",
            "portrait"
        ),
        "GFX_portrait_BEL_x"
    );

    // The same file again: reused; another file of that name: numbered.
    assert_eq!(import_png(project.path(), "portraits", &src).unwrap(), key);
    let other = elsewhere.path().join("Leopold_III.png");
    let mut bytes = png();
    bytes.extend_from_slice(b"trailing");
    std::fs::write(&other, &bytes).unwrap();
    assert_eq!(
        import_png(project.path(), "portraits", &other).unwrap(),
        "Leopold_III_2"
    );
}

#[test]
fn non_png_files_are_refused() {
    let project = tempfile::tempdir().unwrap();
    let src = project.path().join("notes.png");
    std::fs::write(&src, b"hello").unwrap();
    assert!(import_png(project.path(), "portraits", &src).is_err());
    assert!(
        import_png(
            project.path(),
            "portraits",
            &project.path().join("missing.png")
        )
        .is_err()
    );
    assert!(!project.path().join("icons").exists());
}

#[test]
fn keys_are_identifiers() {
    assert_eq!(key_for("King Albert"), "King_Albert");
    assert_eq!(key_for("1936 photo"), "portrait_1936_photo");
    assert_eq!(key_for("日本"), "portrait");
}
