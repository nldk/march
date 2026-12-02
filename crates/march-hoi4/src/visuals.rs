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
//! named, never shipped: tools load it from the user's install. The
//! decisions panel follows `interface/countrydecisionview.gui`
//! (`countrydecisionview` 550 wide with the grid at 14,45; the
//! `category_header` 58 high with its art at −4,8, the icon at 10,16 and the
//! name centred in 74..439; the `decision_category_desc` with the picture
//! at 3,3; `decision_item` slots 41 high with the art 512 × 40, the icon
//! centred at 30,19, the name at 63, the cost right-aligned in 112..432, the
//! timer icon centred at 492,15 and the select button at 465,6).

use crate::game::{child, files, read_text, scalar, script};
use march_diagnostics::FileId;
use march_gamepack::visuals::{
    CharacterCardTemplate, DecisionPanelTemplate, EventWindowTemplate, FocusBoxHints, FontRole,
    GameCategory, GameDecision, Rect, RoleCard, RoleKind, SpritePiece, TextAlign, TextStyle,
    TooltipTemplate, Visuals,
};
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeSet, HashMap, HashSet};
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

/// Light text on the decisions panel's dark art.
const PANEL_TEXT: [u8; 4] = [226, 222, 205, 255];

fn decision_panel() -> DecisionPanelTemplate {
    let body = |size: f32, align: TextAlign| TextStyle {
        size,
        color: PANEL_TEXT,
        font: FontRole::Body,
        align,
    };
    DecisionPanelTemplate {
        width: 502.0,
        entry_height: 41.0,
        frame: Some("GFX_tiled_window2_1b_border".into()),
        frame_border: 64.0,
        content: Rect::new(14.0, 45.0, 530.0, 14.0),
        category_construct: "decisionCategory".into(),
        decision_construct: "decision".into(),
        extend_construct: Some("extendCategory".into()),
        target_field: Some("target".into()),
        target_items: [
            ("targetStates", Some("State")),
            ("stateTarget", Some("State")),
            ("targetCountries", Some("Country")),
            ("targetNonExisting", Some("Country")),
            ("targetArray", None),
            ("targetsDynamic", None),
            ("mapMode", None),
            ("targetRootIf", None),
            ("targetIf", None),
        ]
        .into_iter()
        .map(|(n, k)| (n.to_owned(), k.map(str::to_owned)))
        .collect(),
        name_field: "name".into(),
        desc_field: "desc".into(),
        icon_field: "icon".into(),
        picture_field: "picture".into(),
        cost_field: "cost".into(),
        days_field: "days".into(),
        mission_field: "missionDays".into(),
        good_field: "isGood".into(),
        ai_field: "aiWeight".into(),
        mission_only: vec!["activation".into(), "timeout".into()],
        header_height: 58.0,
        header_sprite: Some("GFX_category_header_bg".into()),
        header_art: Rect::new(-4.0, 8.0, 516.0, 53.0),
        category_icon: Rect::new(10.0, 16.0, 52.0, 40.0),
        category_name: Rect::new(74.0, 22.0, 365.0, 28.0),
        category_name_style: TextStyle {
            size: 19.0,
            color: [240, 232, 206, 255],
            font: FontRole::Heading,
            align: TextAlign::Center,
        },
        desc_sprite: Some("GFX_tiled_decisions_bg_small".into()),
        desc_border: 16.0,
        desc_pad: 6.0,
        desc_picture: Rect::new(3.0, 3.0, 114.0, 101.0),
        desc_text: Rect::new(14.0, 6.0, 470.0, 20.0),
        desc_text_beside_picture: Rect::new(125.0, 9.0, 370.0, 20.0),
        desc_style: body(14.0, TextAlign::Left),
        entry_sprite: Some("GFX_decision_item_bg".into()),
        entry_art: Rect::new(0.0, 0.0, 512.0, 40.0),
        icon: Rect::new(15.0, 4.0, 30.0, 30.0),
        name: Rect::new(63.0, 2.0, 330.0, 32.0),
        name_style: body(15.0, TextAlign::Left),
        cost: Rect::new(112.0, 9.0, 320.0, 20.0),
        cost_style: body(15.0, TextAlign::Right),
        cost_icon: Some("GFX_pol_power".into()),
        timer_icon: Some("GFX_decision_timer_icon_strip".into()),
        timer: Rect::new(478.0, 1.0, 28.0, 28.0),
        select_icon: Some("GFX_decision_select_icon_strip".into()),
        select: Rect::new(465.0, 6.0, 40.0, 28.0),
        progress: Rect::new(9.0, 28.0, 484.0, 8.0),
        progress_good: Some("GFX_decision_item_progress_good".into()),
        progress_bad: Some("GFX_decision_item_progress_bad".into()),
        panel: [36, 36, 34, 255],
        entry_fill: [54, 55, 52, 255],
        ink: PANEL_TEXT,
        border: [96, 92, 80, 255],
        header_fill: [74, 58, 38, 255],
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
        _ => decision_prefix(construct, field),
    }
}

/// The game's own `GFX_decision_<icon>` naming for decision art (MARCH
/// writes the same values).
fn decision_prefix(construct: &str, field: &str) -> Option<&'static str> {
    match (construct, field) {
        ("decision", "icon") => Some("GFX_decision_"),
        ("decisionCategory", "icon") => Some("GFX_decision_category_"),
        ("decisionCategory", "picture") => Some("GFX_decision_cat_picture_"),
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

    fn decision_panel(&self) -> Option<&DecisionPanelTemplate> {
        static T: OnceLock<DecisionPanelTemplate> = OnceLock::new();
        Some(T.get_or_init(decision_panel))
    }

    fn game_decisions(&self, category: &str, install: Option<&Path>) -> Vec<GameDecision> {
        install.map_or_else(Vec::new, |i| game_decisions(i, category))
    }

    fn game_category(&self, id: &str, install: Option<&Path>) -> Option<GameCategory> {
        game_category(install?, id)
    }

    fn spirit_tooltip(&self) -> Option<&TooltipTemplate> {
        static T: OnceLock<TooltipTemplate> = OnceLock::new();
        Some(T.get_or_init(spirit_tooltip))
    }

    fn character_card(&self) -> Option<&CharacterCardTemplate> {
        static T: OnceLock<CharacterCardTemplate> = OnceLock::new();
        Some(T.get_or_init(character_card))
    }

    fn army_catalog(
        &self,
        install: Option<&Path>,
    ) -> Option<std::sync::Arc<march_gamepack::army::ArmyCatalog>> {
        Some(crate::army_catalog::cached(install?))
    }

    fn sprite_name(&self, construct: &str, field: &str, value: &str) -> String {
        match sprite_prefix(construct, field) {
            Some(prefix) if !value.is_empty() && !value.starts_with("GFX_") => {
                format!("{prefix}{value}")
            }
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
        if let Some(prefix) = decision_prefix(construct, field) {
            return install.map_or_else(Vec::new, |i| prefixed_sprites(i, prefix));
        }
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

/// Every sprite of the install named `<prefix><rest>`, as `rest`; names of
/// a longer decision prefix (`GFX_decision_category_…` for decision icons)
/// belong to the other field and are left out.
fn prefixed_sprites(install: &Path, prefix: &str) -> Vec<String> {
    let longer: Vec<&str> = ["GFX_decision_category_", "GFX_decision_cat_picture_"]
        .into_iter()
        .filter(|p| p.len() > prefix.len() && p.starts_with(prefix))
        .collect();
    // Decision art lives in gfx/interface/decisions/ (the panel's own art,
    // e.g. `GFX_decision_AI_item_bg`, does not).
    let mut names = BTreeSet::new();
    for path in files(&install.join("interface"), "gfx") {
        collect(
            &script(&path),
            "gfx/interface/decisions/",
            prefix,
            &mut names,
        );
    }
    let longer: Vec<&str> = longer.iter().map(|l| &l[prefix.len()..]).collect();
    names
        .into_iter()
        .filter(|n| !n.is_empty() && !longer.iter().any(|l| n.starts_with(l)))
        .collect()
}

/// A number written in a decision (`cost = 50`); anything else (a
/// variable, `@constant`) counts as 0.
fn number(nodes: &[PdxNode], key: &str) -> i64 {
    child(nodes, key)
        .and_then(scalar)
        .and_then(|s| s.parse::<f64>().ok())
        .map_or(0, |n| n as i64)
}

/// The icon sprite of a decision: `icon = x`, or the first `key` of an
/// `icon = { key = x trigger = { … } }` list.
fn decision_icon(nodes: &[PdxNode]) -> String {
    let icon = match child(nodes, "icon") {
        Some(PdxValue::Block(b)) => child(b, "key").and_then(scalar),
        Some(v) => scalar(v),
        None => None,
    }
    .unwrap_or_else(|| "generic_decision".to_owned());
    if icon.starts_with("GFX_") {
        icon
    } else {
        format!("GFX_decision_{icon}")
    }
}

/// The game's decisions in category `category`, from
/// `common/decisions/*.txt` of the install, names from the English
/// localisation.
fn game_decisions(install: &Path, category: &str) -> Vec<GameDecision> {
    let mut out = Vec::new();
    for path in files(&install.join("common/decisions"), "txt") {
        let rel = path
            .strip_prefix(install)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        for node in script(&path).into_iter().filter(|n| n.key == category) {
            let PdxValue::Block(decisions) = node.value else {
                continue;
            };
            for d in decisions {
                let PdxValue::Block(body) = &d.value else {
                    continue;
                };
                let has = |k: &str| child(body, k).is_some();
                out.push(GameDecision {
                    name: d.key.clone(),
                    icon: decision_icon(body),
                    cost: number(body, "cost"),
                    days: number(body, "days_remove"),
                    mission_days: number(body, "days_mission_timeout"),
                    conditional: has("visible") || has("available") || has("allowed"),
                    file: rel.clone(),
                    id: d.key,
                });
            }
        }
    }
    let wanted: HashSet<&str> = out.iter().map(|d| d.id.as_str()).collect();
    let names = loc_keys(install, &wanted);
    for d in &mut out {
        if let Some(n) = names.get(&d.id) {
            d.name = n.clone();
        }
    }
    out
}

/// The game's category `id` from `common/decisions/categories/*.txt`.
fn game_category(install: &Path, id: &str) -> Option<GameCategory> {
    let body = files(&install.join("common/decisions/categories"), "txt")
        .into_iter()
        .flat_map(|p| script(&p))
        .find(|n| n.key == id)
        .and_then(|n| match n.value {
            PdxValue::Block(b) => Some(b),
            _ => None,
        })?;
    let icon = child(&body, "icon")
        .and_then(scalar)
        .unwrap_or_else(|| "generic".to_owned());
    let icon = if icon.starts_with("GFX_") {
        icon
    } else {
        format!("GFX_decision_category_{icon}")
    };
    let desc_key = format!("{id}_desc");
    let keys: HashSet<&str> = [id, desc_key.as_str()].into_iter().collect();
    let loc = loc_keys(install, &keys);
    Some(GameCategory {
        id: id.to_owned(),
        name: loc.get(id).cloned().unwrap_or_else(|| id.to_owned()),
        icon,
        desc: loc.get(&desc_key).cloned().unwrap_or_default(),
        picture: child(&body, "picture").and_then(scalar),
    })
}

/// The English localisation of `keys` only: lines `key:0 "text"` of the
/// install's `localisation/english` files (`replace/` wins), without
/// keeping the whole localisation in memory.
fn loc_keys(install: &Path, keys: &HashSet<&str>) -> HashMap<String, String> {
    let dir = install.join("localisation/english");
    let mut out = HashMap::new();
    if keys.is_empty() {
        return out;
    }
    for path in files(&dir, "yml")
        .into_iter()
        .chain(files(&dir.join("replace"), "yml"))
    {
        let Some(text) = read_text(&path) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim_start_matches('\u{feff}').trim();
            let Some((key, rest)) = line.split_once(':') else {
                continue;
            };
            if !keys.contains(key) {
                continue;
            }
            if let (Some(a), Some(b)) = (rest.find('"'), rest.rfind('"'))
                && b > a
            {
                out.insert(key.to_owned(), plain_text(&rest[a + 1..b]));
            }
        }
    }
    out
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

/// Localised text without the game's colour codes (`§Y…§!`).
fn plain_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}
