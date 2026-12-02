//! The army language as the editor reads and writes it — every keyword and
//! field name in one place (pinned by the game pack: contract 2 §7
//! "Starting armies", e.g. `packs/<game>/lib/army.march`):
//!
//! ```text
//! army {
//!     template Infanterie {
//!         name = "Division d'Infanterie"
//!         regiments = [[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade]]
//!         support = [engineer, recon]
//!         namesGroup = BEL_INF_01
//!     }
//!     division "1e Infanterie" { template = Infanterie; at = Province(6446); experience = 10%; equipment = 80% }
//!     division { template = Infanterie; at = Province(516) }   // the next name from the name list
//!     airWing { at = State(6); equipment = fighter_equipment_1; amount = 24 }
//!     production { equipment = infantry_equipment_1; factories = 3 }
//!     paradox { … }   // kept as written
//! }
//! ```
//!
//! A template is named by a key (an identifier divisions refer to); its
//! name in the game is `name` (default: the key). [`army_text`] writes an
//! [`ArmyStart`] in this form (the fallback of "Edit the army" when the
//! pack has no importer); [`crate::model`] reads it.

use march_gamepack::start::{
    AirWingStart, ArmyStart, DivisionStart, ProductionStart, TemplateStart,
};
use march_studio_inspector::model::text::quote;

/// The country setup construct (the army lives in it).
pub const SETUP: &str = "setup";
/// The block inside a country setup.
pub const ARMY: &str = "army";
/// The setup section for players with a DLC (`withDlc "X" { … }`).
pub const WITH_DLC: &str = "withDlc";
/// The finding for a sub-unit or equipment only a DLC unlocks, and how
/// its message names the DLC (`… needs the DLC "By Blood Alone"`).
pub const DLC_FINDING: &str = "E1342";
pub const DLC_FINDING_MARK: &str = "needs the DLC \"";
pub const TEMPLATE: &str = "template";
pub const DIVISION: &str = "division";
pub const AIR_WING: &str = "airWing";
pub const PRODUCTION: &str = "production";
/// Paradox text kept as written, in the army or any entry.
pub const PARADOX: &str = "paradox";

/// Template fields.
pub const REGIMENTS: &str = "regiments";
pub const SUPPORT: &str = "support";
pub const NAMES_GROUP: &str = "namesGroup";
/// The template's (air wing's, production line's) name in the game.
pub const NAME: &str = "name";
/// Division fields.
pub const OF_TEMPLATE: &str = "template";
pub const AT: &str = "at";
pub const EXPERIENCE: &str = "experience";
pub const EQUIPMENT: &str = "equipment";
pub const MANPOWER: &str = "manpower";
pub const NAME_ORDER: &str = "nameOrder";
/// Air wing fields (`at` is the state).
pub const AMOUNT: &str = "amount";
pub const CREATOR: &str = "creator";
pub const DESIGN: &str = "design";
pub const OWNER: &str = "owner";
/// `ace { paradox { … } }` after a wing.
pub const ACE: &str = "ace";
/// Production fields.
pub const FACTORIES: &str = "factories";
pub const PROGRESS: &str = "progress";
pub const EFFICIENCY: &str = "efficiency";
pub const MANUFACTURER: &str = "manufacturer";

/// The prefix of the game's own objects (`game.fighter_equipment_1`), read
/// and dropped (the language takes the bare id).
pub const GAME_PREFIX: &str = "game.";

/// Most columns of regiments, battalions per column and support companies.
pub const MAX_COLUMNS: usize = 5;
pub const MAX_ROWS: usize = 5;
pub const MAX_SUPPORT: usize = 5;

/// Whether `s` can be written as a bare identifier.
pub fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && march_syntax::lexer::Keyword::lookup(s).is_none()
}

/// A name as written: bare when it is an identifier, else quoted.
pub fn name_text(s: &str) -> String {
    if is_ident(s) { s.to_owned() } else { quote(s) }
}

/// A template key for a game name: the name itself when it is an
/// identifier, else its words in PascalCase (`"Division d'Infanterie"` →
/// `DivisionDInfanterie`), not one of `taken` (a number is added).
pub fn template_key(name: &str, taken: &[String]) -> String {
    let base = if is_ident(name) {
        name.to_owned()
    } else {
        let mut s: String = name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                let first = c.next().expect("not empty").to_ascii_uppercase();
                std::iter::once(first).chain(c).collect::<String>()
            })
            .collect();
        if s.is_empty() {
            s = "Template".into();
        }
        if !s.starts_with(|c: char| c.is_ascii_alphabetic()) {
            s.insert(0, 'T');
        }
        if !is_ident(&s) {
            s.push('_');
        }
        s
    };
    if !taken.contains(&base) {
        return base;
    }
    (2..)
        .map(|i| format!("{base}{i}"))
        .find(|k| !taken.contains(k))
        .expect("a free key")
}

/// `10%` (0.1), `12.5%`.
pub fn percent(f: f64) -> String {
    let p = (f * 1000.0).round() / 10.0;
    if p.fract() == 0.0 {
        format!("{}%", p as i64)
    } else {
        format!("{p}%")
    }
}

pub fn province(id: u32) -> String {
    format!("Province({id})")
}

pub fn state(id: u32) -> String {
    format!("State({id})")
}

/// An id of the game's as the language takes it (`fighter_equipment_1`);
/// anything else is quoted.
pub fn game_ref(id: &str) -> String {
    let id = strip_game(id);
    if is_ident(id) {
        id.to_owned()
    } else {
        quote(id)
    }
}

/// `game.x` → `x`.
pub fn strip_game(id: &str) -> &str {
    id.strip_prefix(GAME_PREFIX).unwrap_or(id)
}

pub fn list(items: &[String]) -> String {
    format!("[{}]", items.join(", "))
}

/// `[[infantry, infantry], [artillery_brigade]]`.
pub fn regiments(columns: &[Vec<String>]) -> String {
    let cols: Vec<String> = columns
        .iter()
        .filter(|c| !c.is_empty())
        .map(|c| list(c))
        .collect();
    format!("[{}]", cols.join(", "))
}

/// A `paradox { … }` block at `indent` (`${` escaped).
pub fn paradox_text(text: &str, indent: &str) -> String {
    let text = text.replace("${", "\\${");
    let body: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| format!("{indent}    {}", l.trim_end()))
        .collect();
    format!("{indent}{PARADOX} {{\n{}\n{indent}}}", body.join("\n"))
}

/// Entry fields and kept Paradox parts as a block: on one line when there
/// is nothing kept, else one per line.
fn block(head: &str, fields: &[String], extra: &[String], indent: &str) -> String {
    if extra.is_empty() {
        return format!("{indent}{head} {{ {} }}", fields.join("; "));
    }
    let inner = format!("{indent}    ");
    let mut out = format!("{indent}{head} {{\n");
    for f in fields {
        out.push_str(&format!("{inner}{f}\n"));
    }
    for e in extra {
        out.push_str(e);
        out.push('\n');
    }
    out.push_str(&format!("{indent}}}"));
    out
}

/// A template as a block under key `key` (`indent`: its own
/// indentation); `t.name` is its name in the game (written when it is not
/// the key).
pub fn template_text(key: &str, t: &TemplateStart, indent: &str) -> String {
    let inner = format!("{indent}    ");
    let mut out = format!("{indent}{TEMPLATE} {key} {{\n");
    if !t.name.is_empty() && t.name != key {
        out.push_str(&format!("{inner}{NAME} = {}\n", quote(&t.name)));
    }
    out.push_str(&format!(
        "{inner}{REGIMENTS} = {}\n",
        regiments(&t.regiments)
    ));
    if !t.support.is_empty() {
        out.push_str(&format!("{inner}{SUPPORT} = {}\n", list(&t.support)));
    }
    if let Some(g) = &t.names_group {
        out.push_str(&format!("{inner}{NAMES_GROUP} = {}\n", name_text(g)));
    }
    for v in &t.verbatim {
        out.push_str(&paradox_text(v, &inner));
        out.push('\n');
    }
    out.push_str(&format!("{indent}}}"));
    out
}

/// A division (one line unless it keeps Paradox parts).
pub fn division_text(d: &DivisionStart, indent: &str) -> String {
    let head = match &d.name {
        Some(n) => format!("{DIVISION} {}", quote(n)),
        None => DIVISION.to_owned(),
    };
    let mut fields = vec![
        format!("{OF_TEMPLATE} = {}", d.template),
        format!("{AT} = {}", province(d.province)),
    ];
    if let Some(n) = d.name_order {
        fields.push(format!("{NAME_ORDER} = {n}"));
    }
    if let Some(x) = d.experience {
        fields.push(format!("{EXPERIENCE} = {}", percent(x)));
    }
    if let Some(x) = d.equipment {
        fields.push(format!("{EQUIPMENT} = {}", percent(x)));
    }
    if let Some(x) = d.manpower {
        fields.push(format!("{MANPOWER} = {}", percent(x)));
    }
    let inner = format!("{indent}    ");
    let extra: Vec<String> = d.verbatim.iter().map(|v| paradox_text(v, &inner)).collect();
    block(&head, &fields, &extra, indent)
}

pub fn air_wing_text(w: &AirWingStart, indent: &str) -> String {
    let mut fields = vec![
        format!("{AT} = {}", state(w.state)),
        format!("{EQUIPMENT} = {}", game_ref(&w.equipment)),
        format!("{AMOUNT} = {}", w.amount),
    ];
    let strings = [(NAME, &w.name), (DESIGN, &w.design)];
    for (k, v) in strings {
        if let Some(v) = v {
            fields.push(format!("{k} = {}", quote(v)));
        }
    }
    for (k, v) in [(CREATOR, &w.creator), (OWNER, &w.owner)] {
        if let Some(v) = v {
            fields.push(format!("{k} = {}", name_text(v)));
        }
    }
    let inner = format!("{indent}    ");
    let mut extra = Vec::new();
    if let Some(ace) = &w.ace {
        extra.push(format!(
            "{inner}{ACE} {{\n{}\n{inner}}}",
            paradox_text(ace, &format!("{inner}    "))
        ));
    }
    extra.extend(w.verbatim.iter().map(|v| paradox_text(v, &inner)));
    block(AIR_WING, &fields, &extra, indent)
}

pub fn production_text(p: &ProductionStart, indent: &str) -> String {
    let mut fields = vec![
        format!("{EQUIPMENT} = {}", game_ref(&p.equipment)),
        format!("{FACTORIES} = {}", p.factories),
    ];
    if let Some(x) = p.progress {
        fields.push(format!("{PROGRESS} = {}", percent(x)));
    }
    if let Some(x) = p.efficiency {
        fields.push(format!("{EFFICIENCY} = {x}"));
    }
    if let Some(x) = p.amount {
        fields.push(format!("{AMOUNT} = {x}"));
    }
    for (k, v) in [(DESIGN, &p.variant), (NAME, &p.name)] {
        if let Some(v) = v {
            fields.push(format!("{k} = {}", quote(v)));
        }
    }
    for (k, v) in [(CREATOR, &p.creator), (MANUFACTURER, &p.manufacturer)] {
        if let Some(v) = v {
            fields.push(format!("{k} = {}", name_text(v)));
        }
    }
    let inner = format!("{indent}    ");
    let extra: Vec<String> = p.verbatim.iter().map(|v| paradox_text(v, &inner)).collect();
    block(PRODUCTION, &fields, &extra, indent)
}

/// The whole `army { … }` block at `indent` (its closing brace without a
/// newline after it). Template keys are made from the game names; kept
/// Paradox parts become `paradox { … }` blocks.
pub fn army_text(army: &ArmyStart, indent: &str) -> String {
    let inner = format!("{indent}    ");
    let mut keys: Vec<String> = Vec::new();
    for t in &army.templates {
        let k = template_key(&t.name, &keys);
        keys.push(k);
    }
    let key_of = |name: &str| {
        army.templates
            .iter()
            .position(|t| t.name == name)
            .map_or_else(|| template_key(name, &[]), |i| keys[i].clone())
    };
    let mut parts: Vec<String> = Vec::new();
    for v in &army.verbatim {
        parts.push(paradox_text(v, &inner));
    }
    parts.extend(
        army.templates
            .iter()
            .zip(&keys)
            .map(|(t, k)| template_text(k, t, &inner)),
    );
    parts.extend(army.divisions.iter().map(|d| {
        let d = DivisionStart {
            template: key_of(&d.template),
            ..d.clone()
        };
        division_text(&d, &inner)
    }));
    parts.extend(army.air_wings.iter().map(|w| air_wing_text(w, &inner)));
    parts.extend(army.production.iter().map(|p| production_text(p, &inner)));
    if parts.is_empty() {
        return format!("{indent}{ARMY} {{\n{indent}}}");
    }
    format!("{indent}{ARMY} {{\n{}\n{indent}}}", parts.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        assert_eq!(percent(0.1), "10%");
        assert_eq!(percent(0.125), "12.5%");
        assert_eq!(percent(1.0), "100%");
        assert_eq!(name_text("Infanterie"), "Infanterie");
        assert_eq!(name_text("Chasseurs Ardennais"), "\"Chasseurs Ardennais\"");
        assert_eq!(name_text("for"), "\"for\"");
        assert_eq!(game_ref("fighter_equipment_1"), "fighter_equipment_1");
        assert_eq!(game_ref("game.x"), "x");
        assert_eq!(game_ref("Fokker D.XXI"), "\"Fokker D.XXI\"");
        assert_eq!(strip_game("game.x"), "x");
        assert_eq!(
            regiments(&[vec!["a".into(), "a".into()], vec![], vec!["b".into()]]),
            "[[a, a], [b]]"
        );
    }

    #[test]
    fn keys() {
        assert_eq!(template_key("Infanterie", &[]), "Infanterie");
        assert_eq!(
            template_key("Division d'Infanterie", &[]),
            "DivisionDInfanterie"
        );
        assert_eq!(template_key("1e Cavalerie", &[]), "T1eCavalerie");
        assert_eq!(template_key("", &[]), "Template");
        assert_eq!(
            template_key("Infanterie", &["Infanterie".into()]),
            "Infanterie2"
        );
    }

    #[test]
    fn writes_the_pinned_form() {
        let army = ArmyStart {
            templates: vec![TemplateStart {
                name: "Chasseurs Ardennais".into(),
                regiments: vec![vec!["infantry".into()]],
                verbatim: vec!["priority = 2".into()],
                ..Default::default()
            }],
            divisions: vec![DivisionStart {
                template: "Chasseurs Ardennais".into(),
                province: 6446,
                ..Default::default()
            }],
            air_wings: vec![AirWingStart {
                state: 6,
                equipment: "fighter_equipment_1".into(),
                amount: 24,
                design: Some("Fury".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let text = army_text(&army, "");
        assert!(
            text.contains(
                "template ChasseursArdennais {\n        name = \"Chasseurs Ardennais\"\n"
            )
        );
        assert!(text.contains("        paradox {\n            priority = 2\n        }\n"));
        assert!(text.contains("division { template = ChasseursArdennais; at = Province(6446) }"));
        assert!(text.contains(
            "airWing { at = State(6); equipment = fighter_equipment_1; amount = 24; design = \"Fury\" }"
        ));
    }
}
