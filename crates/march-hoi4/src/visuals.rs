//! Drawing data for editors (contract 2 §6, visuals). The event window
//! follows the 1.20 `interface/eventwindow.gui` (`EventWindow`: top window
//! 581 × 121 with the title at 14,70; the description at 31 in the
//! midsection from y = 121; the bottom window from y = 221 with the picture
//! at 5,5 and the options grid at 215,−1 with 300 × 47 slots). Focus hints
//! follow `interface/nationalfocusview.gui` (`focus_spacing` 96 × 130,
//! `national_focus_item` 165 × 128; goal icons are 100 × 88). The spirit
//! tooltip uses the tooltip text colours of `interface/core.gfx`
//! (`textcolors`: G 0,159,3; R 255,50,50; Y 255,189,0; H 255,189,0;
//! L 195,176,145) and idea icons of 60 × 68 (`gfx/interface/ideas/*.dds`,
//! sprites `GFX_idea_<picture>` in `interface/ideas.gfx`). Game art is
//! named, never shipped: tools load it from the user's install.

use march_diagnostics::FileId;
use march_gamepack::visuals::{
    CharacterCardTemplate, EventWindowTemplate, FocusBoxHints, FontRole, Rect, RoleCard, RoleKind,
    SpritePiece, TextAlign, TextStyle, TooltipTemplate, Visuals,
};
use march_pdx::{PdxNode, PdxValue};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

pub(crate) struct Hoi4Visuals;

/// Top of the bottom window (picture and options).
const BOTTOM: f32 = 221.0;
/// Typewriter ink on the paper texture.
const INK: [u8; 4] = [43, 36, 28, 255];

fn event_window() -> EventWindowTemplate {
    EventWindowTemplate {
        construct: "event".into(),
        title_field: "title".into(),
        desc_field: "desc".into(),
        picture_field: "picture".into(),
        option_child: "option".into(),
        triggered_field: Some("triggeredOnly".into()),
        mtth_field: Some("meanTimeToHappen".into()),
        hidden_field: Some("hidden".into()),
        size: (581.0, 427.0),
        title: Rect::new(14.0, 70.0, 551.0, 32.0),
        title_style: TextStyle {
            size: 22.0,
            color: INK,
            font: FontRole::Typewriter,
            align: TextAlign::Center,
        },
        desc: Rect::new(31.0, 121.0, 512.0, 100.0),
        desc_style: TextStyle {
            size: 15.0,
            color: INK,
            font: FontRole::Typewriter,
            align: TextAlign::Left,
        },
        picture: Rect::new(5.0, BOTTOM + 5.0, 210.0, 176.0),
        // The grid's slot starts at y = −1 inside the bottom window; the
        // button art is 47 high in a 47 slot.
        options: Rect::new(215.0, BOTTOM + 10.0, 300.0, 40.0),
        option_step: 47.0,
        option_style: TextStyle {
            size: 15.0,
            color: [232, 226, 200, 255],
            font: FontRole::Body,
            align: TextAlign::Center,
        },
        option_sprite: Some("GFX_event_option_entry".into()),
        frame: vec![
            SpritePiece {
                sprite: "GFX_event_report_top_win".into(),
                rect: Rect::new(0.0, 0.0, 581.0, 121.0),
            },
            SpritePiece {
                sprite: "GFX_event_report_tileable_midsection".into(),
                rect: Rect::new(0.0, 121.0, 580.0, 100.0),
            },
            SpritePiece {
                sprite: "GFX_event_report_bottom_win".into(),
                rect: Rect::new(0.0, BOTTOM, 581.0, 206.0),
            },
        ],
        paper: [214, 196, 154, 255],
        ink: INK,
        border: [46, 44, 38, 255],
        option_fill: [70, 72, 52, 255],
    }
}

/// The idea tooltip (what the game shows over a national spirit), drawn
/// on the game's dark tooltip tile.
fn spirit_tooltip() -> TooltipTemplate {
    TooltipTemplate {
        width: 380.0,
        frame: None,
        construct: "spirit".into(),
        name_field: "name".into(),
        desc_field: "desc".into(),
        icon_field: "picture".into(),
        modifiers_block: "modifiers".into(),
        extra_blocks: vec![
            "researchBonus".into(),
            "equipmentBonus".into(),
            "targetedModifier".into(),
        ],
        icon_prefix: "GFX_idea_".into(),
        icon_dir: Some("ideas".into()),
        icon_size: [60.0, 68.0],
        padding: 12.0,
        title_size: 17.0,
        body_size: 14.0,
        kind_label: "National spirit".into(),
        fill: [24, 25, 23, 246],
        border: [92, 88, 72, 255],
        // `H` (header) for the name, `W` for lines, `L` for the description.
        title_color: [255, 189, 0, 255],
        text_color: [255, 255, 255, 255],
        desc_color: [195, 176, 145, 255],
        good: [0, 159, 3, 255],
        bad: [255, 50, 50, 255],
        neutral: [255, 189, 0, 255],
    }
}

/// A character as the politics and leader views show it: the large
/// portrait (`gfx/leaders/*`, 156 × 210) beside the name, then the roles
/// with their key values and traits. Fields and roles as in
/// `packs/hoi4/lib/character.march`; mod portraits go in `icons/portraits/`
/// (the `portraits` icon group, see `assets.rs`).
fn character_card() -> CharacterCardTemplate {
    let role = |keyword: &str, label: &str, kind: RoleKind, summary: &[&str]| RoleCard {
        keyword: keyword.into(),
        label: label.into(),
        kind,
        summary: summary.iter().map(|s| (*s).to_owned()).collect(),
        traits_field: Some("traits".into()),
    };
    let skills = ["skill", "attack", "defense", "planning", "logistics"];
    CharacterCardTemplate {
        width: 520.0,
        height: 234.0,
        portrait: [156.0, 210.0],
        construct: "character".into(),
        name_field: "name".into(),
        portrait_field: "portrait".into(),
        portrait_icons: Some("portraits".into()),
        roles: vec![
            role(
                "countryLeader",
                "Country leader",
                RoleKind::Leader,
                &["ideology"],
            ),
            role("advisor", "Advisor", RoleKind::Advisor, &["slot", "cost"]),
            role("corpsCommander", "Corps commander", RoleKind::Army, &skills),
            role("fieldMarshal", "Field marshal", RoleKind::Army, &skills),
            role(
                "navyLeader",
                "Navy leader",
                RoleKind::Navy,
                &["skill", "attack", "defense", "maneuvering", "coordination"],
            ),
        ],
        // The dark olive panels and brass trim of the 1.20 politics view.
        paper: [39, 38, 31, 255],
        ink: [229, 220, 194, 255],
        border: [176, 146, 84, 255],
        chip: [64, 61, 46, 255],
    }
}

const FOCUS: FocusBoxHints = FocusBoxHints {
    spacing: (96.0, 130.0),
    item_size: (165.0, 128.0),
    icon_size: (100.0, 88.0),
};

/// The prefix the game puts before the values of a sprite field (a value
/// starting with `GFX_` is used as it is).
fn sprite_prefix(construct: &str, field: &str) -> Option<&'static str> {
    match (construct, field) {
        ("event", "picture") | ("focus", "icon") | ("character", "portrait") => Some("GFX_"),
        ("spirit", "picture") => Some("GFX_idea_"),
        _ => None,
    }
}

/// Folder holding the textures offered for a sprite field.
fn catalog_folder(construct: &str, field: &str) -> Option<&'static str> {
    match (construct, field) {
        ("event", "picture") => Some("gfx/event_pictures/"),
        ("focus", "icon") => Some("gfx/interface/goals/"),
        ("spirit", "picture") => Some("gfx/interface/ideas/"),
        ("character", "portrait") => Some("gfx/leaders/"),
        _ => None,
    }
}

fn str_value(v: &PdxValue) -> Option<&str> {
    match v {
        PdxValue::Ident(s) | PdxValue::Str(s) => Some(s),
        _ => None,
    }
}

/// `name`s of `spriteType` blocks whose texture lies below `folder` and
/// whose name starts with `prefix`, without the prefix.
fn collect(nodes: &[PdxNode], folder: &str, prefix: &str, out: &mut BTreeSet<String>) {
    for node in nodes {
        let PdxValue::Block(children) = &node.value else {
            continue;
        };
        if node.key.eq_ignore_ascii_case("spriteType") {
            let get = |key: &str| {
                children
                    .iter()
                    .find(|c| c.key.eq_ignore_ascii_case(key))
                    .and_then(|c| str_value(&c.value))
            };
            if let (Some(name), Some(texture)) = (get("name"), get("texturefile")) {
                let texture = texture.replace('\\', "/").to_ascii_lowercase();
                if texture.starts_with(folder)
                    && let Some(value) = name.strip_prefix(prefix)
                {
                    out.insert(value.to_owned());
                }
            }
        } else {
            collect(children, folder, prefix, out);
        }
    }
}

impl Visuals for Hoi4Visuals {
    fn event_window(&self) -> Option<&EventWindowTemplate> {
        static T: OnceLock<EventWindowTemplate> = OnceLock::new();
        Some(T.get_or_init(event_window))
    }

    fn focus_box(&self) -> Option<&FocusBoxHints> {
        Some(&FOCUS)
    }

    fn spirit_tooltip(&self) -> Option<&TooltipTemplate> {
        static T: OnceLock<TooltipTemplate> = OnceLock::new();
        Some(T.get_or_init(spirit_tooltip))
    }

    fn character_card(&self) -> Option<&CharacterCardTemplate> {
        static T: OnceLock<CharacterCardTemplate> = OnceLock::new();
        Some(T.get_or_init(character_card))
    }

    fn sprite_name(&self, construct: &str, field: &str, value: &str) -> String {
        match sprite_prefix(construct, field) {
            Some(prefix) if !value.starts_with("GFX_") => format!("{prefix}{value}"),
            _ => value.to_owned(),
        }
    }

    /// The large flag (82×52) in `gfx/flags/`: of the ideology the country
    /// starts with (`set_politics = { ruling_party = … }` in its history
    /// file), else the plain `<TAG>.tga`, else any ideology's that exists.
    fn country_flag(&self, tag: &str, install: Option<&Path>) -> Option<String> {
        let plain = format!("gfx/flags/{tag}.tga");
        let Some(install) = install else {
            return Some(plain);
        };
        let mut candidates = Vec::new();
        if let Some(party) = ruling_party(install, tag) {
            candidates.push(format!("gfx/flags/{tag}_{party}.tga"));
        }
        candidates.push(plain.clone());
        for ideology in ["neutrality", "democratic", "fascism", "communism"] {
            candidates.push(format!("gfx/flags/{tag}_{ideology}.tga"));
        }
        Some(
            candidates
                .into_iter()
                .find(|c| install.join(c).is_file())
                .unwrap_or(plain),
        )
    }

    fn sprite_catalog(&self, construct: &str, field: &str, install: Option<&Path>) -> Vec<String> {
        let (Some(folder), Some(prefix), Some(install)) = (
            catalog_folder(construct, field),
            sprite_prefix(construct, field),
            install,
        ) else {
            return Vec::new();
        };
        let Ok(dir) = std::fs::read_dir(install.join("interface")) else {
            return Vec::new();
        };
        let mut out = BTreeSet::new();
        // Portraits: the large ones (each has a `_small` twin for lists).
        let small = (construct, field) == ("character", "portrait");
        for entry in dir.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "gfx") {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let (nodes, _) = march_pdx::reader::read_script(&text, FileId(0));
            collect(&nodes, folder, prefix, &mut out);
        }
        if small {
            out.retain(|n| !n.ends_with("_small"));
        }
        out.into_iter().collect()
    }
}

/// `ruling_party` of `set_politics` in `history/countries/<TAG> - *.txt`.
fn ruling_party(install: &Path, tag: &str) -> Option<String> {
    let dir = std::fs::read_dir(install.join("history/countries")).ok()?;
    let prefix = format!("{tag} ");
    let path = dir.flatten().map(|e| e.path()).find(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(&prefix) || n.starts_with(&format!("{tag}-")))
    })?;
    let text = String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned();
    let (nodes, _) = march_pdx::reader::read_script(&text, FileId(0));
    let block = |nodes: &[PdxNode], key: &str| -> Option<Vec<PdxNode>> {
        nodes
            .iter()
            .find(|n| n.key == key)
            .and_then(|n| match &n.value {
                PdxValue::Block(b) => Some(b.clone()),
                _ => None,
            })
    };
    let politics = block(&nodes, "set_politics")?;
    politics
        .iter()
        .find(|n| n.key == "ruling_party")
        .and_then(|n| match &n.value {
            PdxValue::Ident(s) | PdxValue::Str(s) => Some(s.clone()),
            _ => None,
        })
}
