//! The optional `GamePack` capabilities the build tool uses: the generated
//! data layer, the installed game version, the workshop app id and assets.
//! Fixtures are hand-written, never copies of the game's files.

use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use march_pdx::PdxValue;

mod common;

const EFFECTS: &str = "# Effects

## do_thing

* Supported Scopes: COUNTRY
* Supported Targets: none

```
Does a thing.
```
";

const TRIGGERS: &str = "# Triggers

## has_thing

* Supported Scopes: COUNTRY
* Supported Targets: none
";

fn fake_install(name: &str, version: &str) -> std::path::PathBuf {
    let dir = common::temp_dir(name);
    common::write_tree(
        &dir,
        &[
            (
                "launcher-settings.json",
                &format!(r#"{{ "rawVersion": "{version}" }}"#),
            ),
            ("documentation/effects_documentation.md", EFFECTS),
            ("documentation/triggers_documentation.md", TRIGGERS),
        ],
    );
    dir
}

#[test]
fn generated_layer_through_the_trait() {
    let install = fake_install("cap-layer-install", "1.20.0.0");
    let cache = common::temp_dir("cap-layer-cache");
    let pack = Hoi4Pack::bundled().unwrap();
    let layer = pack.generated_layer().expect("HOI4 has a generated layer");
    let path = layer.cached_path(&install, &cache).unwrap();
    assert_eq!(path, cache.join("1.20.0.0").join("generated.toml"));
    assert!(!path.exists(), "cached_path does not write");
    assert_eq!(layer.sync(&install, &cache).unwrap(), path);
    assert!(pack.data().effect("do_thing").is_none());
    let full = layer.load_with(&path).unwrap();
    assert!(full.data().effect("do_thing").is_some());
    assert!(full.data().effect("add_political_power").is_some());
}

#[test]
fn installed_version_is_the_raw_version() {
    let install = fake_install("cap-version", "1.20.0.0");
    let pack = Hoi4Pack::bundled().unwrap();
    assert_eq!(
        pack.installed_version(&install).as_deref(),
        Some("1.20.0.0")
    );
    assert_eq!(
        pack.installed_version(&common::temp_dir("cap-noinstall")),
        None
    );
}

#[test]
fn new_game_version_from_install_or_pack_toml() {
    let pack = Hoi4Pack::bundled().unwrap();
    assert_eq!(
        pack.new_game_version(Some("1.20.0.0")).as_deref(),
        Some("1.20.*")
    );
    assert_eq!(pack.new_game_version(Some("1.9")).as_deref(), Some("1.9.*"));
    assert_eq!(
        pack.new_game_version(None),
        pack.manifest().default_game_version
    );
    assert_eq!(pack.new_game_version(None).as_deref(), Some("1.20.*"));
}

#[test]
fn steam_app_id_comes_from_pack_toml() {
    let pack = Hoi4Pack::bundled().unwrap();
    assert_eq!(pack.steam_app_id(), Some(394360));
}

#[test]
fn asset_spec_has_the_hoi4_values() {
    use march_assets::dds::DdsFormat;
    use march_assets::tga::TgaOrigin;
    let spec = Hoi4Pack::bundled().unwrap().asset_spec().unwrap();
    // Vanilla 1.20 loads DXT1/DXT5 interface textures (`gfx/interface/*.dds`:
    // 26 DXT1, 25 DXT5, e.g. the 45 × 45 DXT5 `archipelago_icon.dds`).
    assert_eq!(spec.icons.format, DdsFormat::DxtAuto);
    let groups: Vec<(&str, &str)> = spec
        .icons
        .groups
        .iter()
        .map(|g| (g.source_dir.as_str(), g.texture_dir.as_str()))
        .collect();
    assert_eq!(
        groups,
        [
            ("", "gfx/interface/{mod_id}"),
            ("focus", "gfx/interface/goals/{mod_id}"),
            ("ideas", "gfx/interface/ideas/{mod_id}"),
            ("decisions", "gfx/interface/decisions/{mod_id}"),
            (
                "decision_categories",
                "gfx/interface/decisions/categories/{mod_id}"
            ),
            ("technologies", "gfx/interface/technologies/{mod_id}"),
            ("portraits", "gfx/leaders/{mod_id}"),
            ("ideologies", "gfx/interface/ideologies/{mod_id}"),
        ]
    );
    let sprites = |i: usize| -> Vec<(String, String)> {
        spec.icons.groups[i]
            .sprites
            .iter()
            .map(|s| (s.gfx_file.clone(), s.name_pattern.clone()))
            .collect()
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        sprites(0),
        [pair("interface/{mod_id}_icons.gfx", "GFX_{name}")]
    );
    assert_eq!(
        sprites(1),
        [
            pair("interface/{mod_id}_goals.gfx", "GFX_{name}"),
            pair("interface/{mod_id}_goals_shine.gfx", "GFX_{name}_shine"),
        ]
    );
    assert_eq!(
        sprites(2),
        [pair("interface/{mod_id}_ideas.gfx", "GFX_idea_{name}")]
    );
    assert_eq!(
        sprites(3),
        [pair(
            "interface/{mod_id}_decisions.gfx",
            "GFX_decision_{name}"
        )]
    );
    assert_eq!(
        sprites(4),
        [pair(
            "interface/{mod_id}_decision_categories.gfx",
            "GFX_decision_category_{name}"
        )]
    );
    // Technology icons: `GFX_<tech id>_medium`, as the research screen
    // reads them.
    assert_eq!(
        sprites(5),
        [pair(
            "interface/{mod_id}_technologies.gfx",
            "GFX_{name}_medium"
        )]
    );
    // Character portraits: `portrait = x` → `GFX_<mod>__x` (the character
    // hook adds `GFX_` to the resolved name).
    assert_eq!(
        sprites(6),
        [pair("interface/{mod_id}_portraits.gfx", "GFX_{name}")]
    );
    // Ideology icons: the game's `GFX_ideology_<id>_group`.
    assert_eq!(
        sprites(7),
        [pair(
            "interface/{mod_id}_ideologies.gfx",
            "GFX_ideology_{name}_group"
        )]
    );
    assert!(spec.icons.groups[0].sprites[0].extra.is_empty());
    assert!(spec.icons.groups[1].sprites[0].extra.is_empty());

    let shine = &spec.icons.groups[1].sprites[1].extra;
    let keys: Vec<&str> = shine.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(
        keys,
        ["effectFile", "animation", "animation", "legacy_lazy_load"]
    );
    assert_eq!(
        shine[0].value,
        PdxValue::Str("gfx/FX/buttonstate.lua".into())
    );
    assert_eq!(shine[3].value, PdxValue::Ident("no".into()));
    let anim = |i: usize, key: &str| -> PdxValue {
        let PdxValue::Block(body) = &shine[i].value else {
            panic!("animation is a block")
        };
        body.iter().find(|n| n.key == key).unwrap().value.clone()
    };
    for i in [1, 2] {
        assert_eq!(
            anim(i, "animationmaskfile"),
            PdxValue::Str("{texture}".into())
        );
        assert_eq!(
            anim(i, "animationtexturefile"),
            PdxValue::Str("gfx/interface/goals/shine_overlay.dds".into())
        );
        assert_eq!(anim(i, "animationlooping"), PdxValue::Ident("no".into()));
        assert_eq!(
            anim(i, "animationtime"),
            PdxValue::Fixed(march_pdx::Fixed(750))
        );
        assert_eq!(anim(i, "animationdelay"), PdxValue::Int(0));
        assert_eq!(anim(i, "animationblendmode"), PdxValue::Str("add".into()));
        assert_eq!(anim(i, "animationtype"), PdxValue::Str("scrolling".into()));
        let PdxValue::Block(offset) = anim(i, "animationrotationoffset") else {
            panic!()
        };
        assert_eq!(
            (offset[0].key.as_str(), &offset[0].value),
            ("x", &PdxValue::Int(0))
        );
        assert_eq!(
            (offset[1].key.as_str(), &offset[1].value),
            ("y", &PdxValue::Int(0))
        );
        let PdxValue::Block(scale) = anim(i, "animationtexturescale") else {
            panic!()
        };
        assert_eq!(
            (scale[0].key.as_str(), &scale[0].value),
            ("x", &PdxValue::Int(1))
        );
        assert_eq!(
            (scale[1].key.as_str(), &scale[1].value),
            ("y", &PdxValue::Int(1))
        );
    }
    assert_eq!(anim(1, "animationrotation"), PdxValue::Int(-90));
    assert_eq!(anim(2, "animationrotation"), PdxValue::Int(90));

    let sizes: Vec<(&str, u32, u32)> = spec
        .flags
        .sizes
        .iter()
        .map(|s| (s.dir.as_str(), s.width, s.height))
        .collect();
    assert_eq!(
        sizes,
        [
            ("gfx/flags", 82, 52),
            ("gfx/flags/medium", 41, 26),
            ("gfx/flags/small", 10, 7)
        ]
    );
    assert_eq!(spec.flags.origin, TgaOrigin::BottomLeft);
    assert!((spec.flags.aspect_tolerance - 0.02).abs() < 1e-6);
}

fn png() -> Vec<u8> {
    let img = image::RgbaImage::new(4, 4);
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

#[test]
fn focus_icons_build_with_the_hoi4_spec() {
    let spec = Hoi4Pack::bundled().unwrap().asset_spec().unwrap();
    let images = vec![march_assets::SourceImage {
        path: "focus/industry.png".into(),
        file: march_diagnostics::FileId(1),
        bytes: png(),
    }];
    let (out, diags) = march_assets::icons::build_icons(&spec.icons, "belgium", &images);
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(
        out.textures[0].path,
        "gfx/interface/goals/belgium/belgium__industry.dds"
    );
    let shine = out
        .gfx
        .iter()
        .find(|f| f.path == "interface/belgium_goals_shine.gfx")
        .unwrap();
    let text = march_pdx::write_script(&shine.nodes);
    assert!(
        text.contains("name = \"GFX_belgium__industry_shine\""),
        "{text}"
    );
    assert!(
        text.contains("animationmaskfile = \"gfx/interface/goals/belgium/belgium__industry.dds\""),
        "{text}"
    );
    assert!(text.contains("animationtime = 0.75"), "{text}");
}
