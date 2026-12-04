//! Enum values read from the installed game (`[[enum]] objects`, contract 2
//! §4.6): sub-ideologies and leader traits, named as in the game files.

use march_gamepack::GameObject;
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

fn object(id: &str) -> GameObject {
    GameObject {
        id: id.to_owned(),
        name: id.to_owned(),
        props: BTreeMap::new(),
    }
}

fn block(value: &PdxValue) -> &[PdxNode] {
    match value {
        PdxValue::Block(nodes) => nodes,
        _ => &[],
    }
}

/// Keys of the blocks inside every top-level `key = { … }` of the `.txt`
/// files in `dir`, in file order, without duplicates.
fn entries_of(dir: &Path, key: &str) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if node.key != key {
                continue;
            }
            for entry in block(&node.value) {
                if matches!(entry.value, PdxValue::Block(_)) && seen.insert(entry.key.clone()) {
                    out.push(object(&entry.key));
                }
            }
        }
    }
    out
}

/// Keys of the top-level blocks of the `.txt` files in `dir`, in file
/// order, without duplicates (`political_actions = { … }`).
fn top_level_blocks(dir: &Path) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if matches!(node.value, PdxValue::Block(_)) && seen.insert(node.key.clone()) {
                out.push(object(&node.key));
            }
        }
    }
    out
}

/// The bare items of every `key = { a b }` block at the top of the `.txt`
/// files in `dir` (`technology_categories = { industry … }`).
fn listed(dir: &Path, key: &str) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if node.key != key {
                continue;
            }
            for item in block(&node.value) {
                if let (true, PdxValue::Ident(id)) = (item.key.is_empty(), &item.value)
                    && seen.insert(id.clone())
                {
                    out.push(object(id));
                }
            }
        }
    }
    out
}

/// Keys two levels inside `key = { group = { name = { … } } }`
/// (`ideas = { country = { BEL_x = { … } } }`), without duplicates.
fn nested_entries(dir: &Path, key: &str) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if node.key != key {
                continue;
            }
            for group in block(&node.value) {
                for entry in block(&group.value) {
                    if matches!(entry.value, PdxValue::Block(_)) && seen.insert(entry.key.clone()) {
                        out.push(object(&entry.key));
                    }
                }
            }
        }
    }
    out
}

/// Technologies get `category` (the research screen folder they are
/// shown in, `infantry_folder`) and `categoryName` (its English name,
/// "Infantry"): the Studio's setup editor groups them by it.
fn technology_folders(dir: &Path, techs: &mut [GameObject], loc: &HashMap<String, String>) {
    let mut folder: HashMap<String, String> = HashMap::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if node.key != "technologies" {
                continue;
            }
            for tech in block(&node.value) {
                let name = block(&tech.value)
                    .iter()
                    .filter(|e| e.key == "folder")
                    .flat_map(|e| block(&e.value))
                    .find_map(|e| match (&e.value, e.key == "name") {
                        (PdxValue::Ident(n), true) => Some(n.clone()),
                        _ => None,
                    });
                if let Some(n) = name {
                    folder.entry(tech.key.clone()).or_insert(n);
                }
            }
        }
    }
    for t in techs {
        if let Some(f) = folder.get(&t.id) {
            let name = loc
                .get(f)
                .map(|n| plain(n))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| f.clone());
            t.props.insert("category".into(), f.clone());
            t.props.insert("categoryName".into(), name);
        }
    }
}

/// `common/autonomous_states`: the `id` of every `autonomy_state`.
fn autonomy_levels(dir: &Path) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if node.key != "autonomy_state" {
                continue;
            }
            for entry in block(&node.value) {
                if let (true, PdxValue::Ident(id)) = (entry.key == "id", &entry.value)
                    && seen.insert(id.clone())
                {
                    out.push(object(id));
                }
            }
        }
    }
    out
}

/// `dlc_metadata/dlc_info`: every DLC's `name` as `has_dlc` takes it
/// (`"By Blood Alone"`), owned or not.
pub(crate) fn dlc_names(install: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for path in super::game::files(&install.join("dlc_metadata/dlc_info"), "txt") {
        for node in super::game::script(&path) {
            if node.key != "dlcs" {
                continue;
            }
            for dlc in block(&node.value) {
                for entry in block(&dlc.value) {
                    if let (true, PdxValue::Str(n) | PdxValue::Ident(n)) =
                        (entry.key == "name", &entry.value)
                        && !out.contains(n)
                    {
                        out.push(n.clone());
                    }
                }
            }
        }
    }
    out
}

/// `common/ideologies`: the `types` of every ideology (`conservatism`).
fn sub_ideologies(install: &Path) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(&install.join("common/ideologies"), "txt") {
        for root in super::game::script(&path)
            .iter()
            .filter(|n| n.key == "ideologies")
        {
            for ideology in block(&root.value) {
                for types in block(&ideology.value).iter().filter(|n| n.key == "types") {
                    for t in block(&types.value) {
                        if seen.insert(t.key.clone()) {
                            out.push(object(&t.key));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Character role constructs (packs/hoi4/lib/character.march) in the
/// order `roles` lists them; `operative` is the game's operative leader,
/// which no MARCH role is.
const ROLE_ORDER: [&str; 6] = [
    "countryLeader",
    "advisor",
    "corpsCommander",
    "fieldMarshal",
    "navyLeader",
    "operative",
];

/// The role constructs a unit leader trait `type` (`land`, `navy`, …)
/// applies to. Field marshals also take corps commander traits.
fn unit_roles(kind: &str) -> &'static [&'static str] {
    match kind {
        "land" | "corps_commander" => &["corpsCommander", "fieldMarshal"],
        "field_marshal" => &["fieldMarshal"],
        "navy" => &["navyLeader"],
        "operative" => &["operative"],
        _ => &["corpsCommander", "fieldMarshal", "navyLeader"],
    }
}

/// `roles` prop text: `roles` in [`ROLE_ORDER`], space-separated.
fn roles_text(roles: &HashSet<&str>) -> String {
    ROLE_ORDER
        .iter()
        .filter(|r| roles.contains(*r))
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Unit leader traits get `roles` from their `type` (one name or a list;
/// none means every kind of leader).
fn unit_trait_roles(install: &Path, traits: &mut [GameObject]) {
    let mut by_id: HashMap<String, HashSet<&str>> = HashMap::new();
    for path in super::game::files(&install.join("common/unit_leader"), "txt") {
        for node in super::game::script(&path) {
            if node.key != "leader_traits" {
                continue;
            }
            for entry in block(&node.value) {
                let PdxValue::Block(body) = &entry.value else {
                    continue;
                };
                let kinds: Vec<String> = match body.iter().find(|n| n.key == "type") {
                    Some(n) => match &n.value {
                        PdxValue::Block(items) => items
                            .iter()
                            .filter_map(|i| super::game::scalar(&i.value))
                            .collect(),
                        v => super::game::scalar(v).into_iter().collect(),
                    },
                    None => vec![String::new()],
                };
                let roles = by_id.entry(entry.key.clone()).or_default();
                for k in &kinds {
                    roles.extend(unit_roles(k));
                }
            }
        }
    }
    for t in traits {
        if let Some(roles) = by_id.get(&t.id) {
            t.props.insert("roles".into(), roles_text(roles));
        }
    }
}

/// Country leader traits get `roles` from the game's characters: those
/// written in a `country_leader` and/or an `advisor` (traits no character
/// uses get none: offered for both).
fn leader_trait_roles(install: &Path, traits: &mut [GameObject]) {
    let mut by_id: HashMap<String, HashSet<&str>> = HashMap::new();
    for path in super::game::files(&install.join("common/characters"), "txt") {
        for root in super::game::script(&path)
            .iter()
            .filter(|n| n.key == "characters")
        {
            for character in block(&root.value) {
                for (key, role) in [("country_leader", "countryLeader"), ("advisor", "advisor")] {
                    for r in block(&character.value).iter().filter(|n| n.key == key) {
                        for t in block(&r.value).iter().filter(|n| n.key == "traits") {
                            for item in block(&t.value) {
                                if let Some(id) = super::game::scalar(&item.value) {
                                    by_id.entry(id).or_default().insert(role);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for t in traits {
        if let Some(roles) = by_id.get(&t.id) {
            t.props.insert("roles".into(), roles_text(roles));
        }
    }
}

/// Localised text without the game's formatting (`§Y…§!` colours,
/// `£icon£`), trimmed.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '§' => {
                chars.next();
            }
            '£' => {
                for c in chars.by_ref() {
                    if c == '£' || c.is_whitespace() {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Names from the English localisation where the game has one.
fn localise(objects: &mut [GameObject], loc: &HashMap<String, String>) {
    for o in objects {
        if let Some(name) = loc
            .get(&o.id)
            .map(|t| plain(&expand(t, loc)))
            .filter(|n| !n.is_empty() && !n.contains('$'))
        {
            o.name = name;
        }
    }
}

/// `$KEY$` references to other localisation keys replaced by their text
/// (one level, as the traits use them: `$CHI_dubious_loyalty$`).
fn expand(text: &str, loc: &HashMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('$') {
        let Some(len) = rest[start + 1..].find('$') else {
            break;
        };
        let key = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match loc.get(key) {
            Some(t) if !t.contains('$') => out.push_str(t),
            _ => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Adds `SubIdeology`, `LeaderTrait` (country leaders and advisors),
/// `UnitLeaderTrait` (army and navy leaders), `GameDecisionCategory`
/// (common/decisions/categories), `ResearchCategory` (common/
/// technology_tags), `EquipmentType` (common/units/equipment, common/
/// equipment_groups), `OpinionModifier` (common/opinion_modifiers) and the
/// setup's game objects to `objects`. Traits carry `roles` (the character
/// role constructs they are for) and their English names.
pub(crate) fn load(
    install: &Path,
    loc: &HashMap<String, String>,
    objects: &mut BTreeMap<String, Vec<GameObject>>,
) {
    objects.insert(
        "GameDecisionCategory".into(),
        top_level_blocks(&install.join("common/decisions/categories")),
    );
    objects.insert(
        "ResearchCategory".into(),
        listed(
            &install.join("common/technology_tags"),
            "technology_categories",
        ),
    );
    // Equipment types and archetypes, then equipment groups.
    let mut equipment = entries_of(&install.join("common/units/equipment"), "equipments");
    for group in top_level_blocks(&install.join("common/equipment_groups")) {
        if !equipment.iter().any(|e| e.id == group.id) {
            equipment.push(group);
        }
    }
    objects.insert("EquipmentType".into(), equipment);
    objects.insert("SubIdeology".into(), sub_ideologies(install));
    let mut leader = entries_of(&install.join("common/country_leader"), "leader_traits");
    leader_trait_roles(install, &mut leader);
    localise(&mut leader, loc);
    objects.insert("LeaderTrait".into(), leader);
    let mut unit = entries_of(&install.join("common/unit_leader"), "leader_traits");
    unit_trait_roles(install, &mut unit);
    localise(&mut unit, loc);
    objects.insert("UnitLeaderTrait".into(), unit);
    // Starting positions (lib/setup.march).
    let common = install.join("common");
    objects.insert(
        "PartyIdeology".into(),
        entries_of(&common.join("ideologies"), "ideologies"),
    );
    objects.insert(
        "Idea".into(),
        nested_entries(&common.join("ideas"), "ideas"),
    );
    let mut techs = entries_of(&common.join("technologies"), "technologies");
    technology_folders(&common.join("technologies"), &mut techs, loc);
    localise(&mut techs, loc);
    let research = crate::tech_data::read(install);
    research.annotate(&mut techs);
    objects.insert("TechFolder".into(), research.folders(install));
    objects.insert("VisibleTechnology".into(), research.visible_objects());
    objects.insert("Technology".into(), techs);
    objects.insert(
        "UnitCategory".into(),
        listed(&common.join("unit_tags"), "sub_unit_categories"),
    );
    let mut modules = entries_of(&common.join("units/equipment/modules"), "equipment_modules");
    modules.retain(|m| m.id != "limit");
    objects.insert("EquipmentModule".into(), modules);
    objects.insert(
        "Character".into(),
        entries_of(&common.join("characters"), "characters"),
    );
    objects.insert(
        "StateCategory".into(),
        entries_of(&common.join("state_category"), "state_categories"),
    );
    objects.insert(
        "Building".into(),
        entries_of(&common.join("buildings"), "buildings"),
    );
    objects.insert(
        "Resource".into(),
        entries_of(&common.join("resources"), "resources"),
    );
    // Terrain categories (`categories = { plains = { … } }`): a province's
    // terrain in map/definition.csv.
    objects.insert(
        "Terrain".into(),
        entries_of(&common.join("terrain"), "categories"),
    );
    objects.insert(
        "FactionTemplate".into(),
        top_level_blocks(&common.join("factions/templates")),
    );
    objects.insert(
        "AutonomyLevel".into(),
        autonomy_levels(&common.join("autonomous_states")),
    );
    // Opinion modifiers (`opinion_modifiers = { large_increase = { … } }`).
    objects.insert(
        "OpinionModifier".into(),
        entries_of(&common.join("opinion_modifiers"), "opinion_modifiers"),
    );
    objects.insert(
        "Dlc".into(),
        dlc_names(install).iter().map(|n| object(n)).collect(),
    );
}
