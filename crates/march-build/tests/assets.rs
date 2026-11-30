//! `icons/` and `flags/` in the build (spec §10): converted with the game
//! pack's asset spec, written next to the compiler's files.

mod common;

use common::*;
use march_build::build::{BuildMode, BuildReport, build};
use march_build::compiler::{BuiltAssets, CompileResult, Compiler, GeneratedFile};
use march_build::project::Project;
use march_build::render::render_all;
use march_build::variant::{Variant, VariantSpec, resolve_variant};
use march_gamepack::GamePack;
use std::fs;
use std::path::Path;

fn pack() -> FakePack {
    FakePack {
        assets: Some(asset_spec()),
        ..FakePack::default()
    }
}

fn assets_project(root: &Path) -> Project {
    write(root, "mod.toml", MOD_TOML);
    write(root, "src/main.march", "x");
    write_bytes(root, "icons/a.png", &png(2, 2));
    write_bytes(root, "icons/big/b.png", &png(2, 2));
    write_bytes(root, "flags/BEL.png", &png(4, 2));
    load(root)
}

fn run(p: &Project, pack: &FakePack, compiler: &dyn Compiler, mode: BuildMode) -> BuildReport {
    let v = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    build(p, &v, pack, compiler, mode).unwrap()
}

#[test]
fn icons_and_flags_are_built_into_the_mod_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let p = assets_project(tmp.path());
    let report = run(&p, &pack(), &FakeCompiler::default(), BuildMode::Write);
    assert!(report.written, "{:?}", report.diagnostics);
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let mod_dir = tmp.path().join("target/default/widgets");
    assert_eq!(
        tree(&mod_dir),
        [
            "descriptor.mod",
            "flags/BEL.tga",
            "flags/small/BEL.tga",
            "gfx/widgets.gfx",
            "gfx/widgets_big.gfx",
            "out/main.txt",
            "tex/big/widgets__b.dds",
            "tex/widgets/widgets__a.dds",
        ]
    );
    let gfx = fs::read_to_string(mod_dir.join("gfx/widgets_big.gfx")).unwrap();
    assert!(gfx.contains("name = \"S_widgets__b\""), "{gfx}");
    assert!(gfx.contains("name = \"S_widgets__b_alt\""), "{gfx}");
    assert!(
        gfx.contains("texturefile = \"tex/big/widgets__b.dds\""),
        "{gfx}"
    );
    let dds = fs::read(mod_dir.join("tex/widgets/widgets__a.dds")).unwrap();
    assert_eq!(&dds[..4], b"DDS ");
    let tga = fs::read(mod_dir.join("flags/BEL.tga")).unwrap();
    assert_eq!(tga[2], 2, "uncompressed true-colour TGA");
    assert_eq!(u16::from_le_bytes([tga[12], tga[13]]), 4);

    let sprites: Vec<(&str, Vec<&str>)> = report
        .assets
        .icons
        .iter()
        .map(|i| {
            (
                i.key.as_str(),
                i.sprites.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        sprites,
        [
            ("a", vec!["S_widgets__a"]),
            ("b", vec!["S_widgets__b", "S_widgets__b_alt"])
        ]
    );
    assert_eq!(report.assets.flags, ["BEL"]);
}

/// Sees the built assets through the compile seam and writes their names.
struct AssetAwareCompiler;

impl Compiler for AssetAwareCompiler {
    fn compile(&self, _: &Project, _: &Variant, _: &dyn GamePack) -> CompileResult {
        unreachable!("the build calls compile_with_assets")
    }
    fn compile_with_assets(
        &self,
        _: &Project,
        _: &Variant,
        _: &dyn GamePack,
        assets: &BuiltAssets,
    ) -> CompileResult {
        let names: Vec<String> = assets.icons.iter().map(|i| i.name.clone()).collect();
        CompileResult {
            files: vec![GeneratedFile {
                path: "seen.txt".into(),
                bytes: format!("{names:?} {:?}", assets.flags).into_bytes(),
            }],
            ..CompileResult::default()
        }
    }
}

#[test]
fn the_compiler_sees_the_built_assets() {
    let tmp = tempfile::tempdir().unwrap();
    let p = assets_project(tmp.path());
    let report = run(&p, &pack(), &AssetAwareCompiler, BuildMode::Write);
    assert!(report.written, "{:?}", report.diagnostics);
    assert_eq!(
        fs::read_to_string(tmp.path().join("target/default/widgets/seen.txt")).unwrap(),
        r#"["widgets__a", "widgets__b"] ["BEL"]"#
    );
}

#[test]
fn compile_defaults_to_compile_without_assets() {
    let tmp = tempfile::tempdir().unwrap();
    let p = assets_project(tmp.path());
    let v = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let result =
        FakeCompiler::default().compile_with_assets(&p, &v, &pack(), &BuiltAssets::default());
    assert_eq!(result.files.len(), 1);
}

#[test]
fn asset_diagnostics_point_at_the_asset_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = {
        write(root, "mod.toml", MOD_TOML);
        write(root, "icons/notes.txt", "not an image");
        write_bytes(root, "icons/broken.png", b"not a png");
        load(root)
    };
    let report = run(&p, &pack(), &FakeCompiler::default(), BuildMode::Write);
    assert!(!report.written);
    let mut codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code).collect();
    codes.sort();
    assert_eq!(codes, ["E1001", "W1002"], "{:?}", report.diagnostics);
    let shown = render_all(&report.diagnostics, &p.sources, false);
    assert!(shown.contains("--> icons/broken.png"), "{shown}");
    assert!(shown.contains("--> icons/notes.txt"), "{shown}");
    assert!(!root.join("target").exists());
}

#[test]
fn without_an_asset_spec_asset_folders_are_ignored() {
    let tmp = tempfile::tempdir().unwrap();
    let p = assets_project(tmp.path());
    let report = run(
        &p,
        &FakePack::default(),
        &FakeCompiler::default(),
        BuildMode::Write,
    );
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    assert_eq!(
        tree(&tmp.path().join("target/default/widgets")),
        ["descriptor.mod", "out/main.txt"]
    );
    assert!(report.assets.icons.is_empty());
}

#[test]
fn an_asset_and_a_compiled_file_with_one_path_is_e0908() {
    let tmp = tempfile::tempdir().unwrap();
    let p = assets_project(tmp.path());
    let compiler = FakeCompiler {
        extra: vec![GeneratedFile {
            path: "gfx/widgets.gfx".into(),
            bytes: b"x".to_vec(),
        }],
        ..FakeCompiler::default()
    };
    let report = run(&p, &pack(), &compiler, BuildMode::Write);
    assert!(!report.written);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "E0908" && d.message.contains("gfx/widgets.gfx")),
        "{:?}",
        report.diagnostics
    );
}

#[test]
fn check_mode_builds_assets_but_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let p = assets_project(tmp.path());
    let report = run(&p, &pack(), &FakeCompiler::default(), BuildMode::Check);
    assert!(!report.written);
    assert_eq!(report.assets.icons.len(), 2);
    assert!(!tmp.path().join("target").exists());
}
