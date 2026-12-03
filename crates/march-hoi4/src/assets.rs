//! How `icons/` and `flags/` become HOI4 files (contract 2 §7, track F).

use march_assets::AssetSpec;
use march_assets::dds::DdsFormat;
use march_assets::flags::{FlagSize, FlagSpec};
use march_assets::icons::{IconGroup, IconSpec, SpriteTemplate};
use march_assets::tga::TgaOrigin;
use march_pdx::{Fixed, PdxNode, PdxValue};

fn node(key: &str, value: PdxValue) -> PdxNode {
    PdxNode::new(key, value)
}

fn s(text: &str) -> PdxValue {
    PdxValue::Str(text.to_owned())
}

fn xy(x: i64, y: i64) -> PdxValue {
    PdxValue::Block(vec![
        node("x", PdxValue::Int(x)),
        node("y", PdxValue::Int(y)),
    ])
}

/// One of the two shine animations of the game's focus icon sprites.
fn shine_animation(rotation: i64) -> PdxNode {
    node(
        "animation",
        PdxValue::Block(vec![
            node("animationmaskfile", s("{texture}")),
            node(
                "animationtexturefile",
                s("gfx/interface/goals/shine_overlay.dds"),
            ),
            node("animationrotation", PdxValue::Int(rotation)),
            node("animationlooping", PdxValue::Ident("no".into())),
            node("animationtime", PdxValue::Fixed(Fixed(750))),
            node("animationdelay", PdxValue::Int(0)),
            node("animationblendmode", s("add")),
            node("animationtype", s("scrolling")),
            node("animationrotationoffset", xy(0, 0)),
            node("animationtexturescale", xy(1, 1)),
        ]),
    )
}

fn sprite(gfx_file: &str, name_pattern: &str, extra: Vec<PdxNode>) -> SpriteTemplate {
    SpriteTemplate {
        gfx_file: gfx_file.to_owned(),
        name_pattern: name_pattern.to_owned(),
        extra,
    }
}

fn group(source_dir: &str, texture_dir: &str, sprites: Vec<SpriteTemplate>) -> IconGroup {
    IconGroup {
        source_dir: source_dir.to_owned(),
        texture_dir: texture_dir.to_owned(),
        sprites,
    }
}

fn flag_size(dir: &str, width: u32, height: u32) -> FlagSize {
    FlagSize {
        dir: dir.to_owned(),
        width,
        height,
    }
}

pub(crate) fn spec() -> AssetSpec {
    let shine = vec![
        node("effectFile", s("gfx/FX/buttonstate.lua")),
        shine_animation(-90),
        shine_animation(90),
        node("legacy_lazy_load", PdxValue::Ident("no".into())),
    ];
    AssetSpec {
        icons: IconSpec {
            // Block-compressed like the game's own DXT1/DXT5 interface
            // textures (`gfx/interface/*.dds`), about a quarter of the size.
            format: DdsFormat::DxtAuto,
            groups: vec![
                group(
                    "",
                    "gfx/interface/{mod_id}",
                    vec![sprite("interface/{mod_id}_icons.gfx", "GFX_{name}", vec![])],
                ),
                group(
                    "focus",
                    "gfx/interface/goals/{mod_id}",
                    vec![
                        sprite("interface/{mod_id}_goals.gfx", "GFX_{name}", vec![]),
                        sprite(
                            "interface/{mod_id}_goals_shine.gfx",
                            "GFX_{name}_shine",
                            shine,
                        ),
                    ],
                ),
                group(
                    "ideas",
                    "gfx/interface/ideas/{mod_id}",
                    vec![sprite(
                        "interface/{mod_id}_ideas.gfx",
                        "GFX_idea_{name}",
                        vec![],
                    )],
                ),
                // Decision icons: `icon = <name>` → `GFX_decision_<name>`.
                group(
                    "decisions",
                    "gfx/interface/decisions/{mod_id}",
                    vec![sprite(
                        "interface/{mod_id}_decisions.gfx",
                        "GFX_decision_{name}",
                        vec![],
                    )],
                ),
                // Category icons: `GFX_decision_category_<name>`.
                group(
                    "decision_categories",
                    "gfx/interface/decisions/categories/{mod_id}",
                    vec![sprite(
                        "interface/{mod_id}_decision_categories.gfx",
                        "GFX_decision_category_{name}",
                        vec![],
                    )],
                ),
                // Technology icons: `icons/technologies/BelgianRifle.png`
                // → `GFX_<mod_id>__BelgianRifle_medium`, the sprite the
                // research screen looks up for technology
                // `<mod_id>__BelgianRifle` (`GFX_<tech>_medium`, as the
                // game's interface/Technologies.gfx).
                group(
                    "technologies",
                    "gfx/interface/technologies/{mod_id}",
                    vec![sprite(
                        "interface/{mod_id}_technologies.gfx",
                        "GFX_{name}_medium",
                        vec![],
                    )],
                ),
                // Character portraits (156 × 210 like the game's):
                // `portrait = <name>` → `GFX_<name>` once resolved.
                group(
                    "portraits",
                    "gfx/leaders/{mod_id}",
                    vec![sprite(
                        "interface/{mod_id}_portraits.gfx",
                        "GFX_{name}",
                        vec![],
                    )],
                ),
                // Ideology icons, named as the game names them
                // (interface/countrypoliticsview.gfx
                // `GFX_ideology_democratic_group`): `icons/ideologies/
                // Monarchism.png` → `GFX_ideology_<mod>__Monarchism_group`,
                // the sprite of `ideology Monarchism`.
                group(
                    "ideologies",
                    "gfx/interface/ideologies/{mod_id}",
                    vec![sprite(
                        "interface/{mod_id}_ideologies.gfx",
                        "GFX_ideology_{name}_group",
                        vec![],
                    )],
                ),
            ],
        },
        flags: FlagSpec {
            sizes: vec![
                flag_size("gfx/flags", 82, 52),
                flag_size("gfx/flags/medium", 41, 26),
                flag_size("gfx/flags/small", 10, 7),
            ],
            origin: TgaOrigin::BottomLeft,
            aspect_tolerance: 0.02,
        },
    }
}
