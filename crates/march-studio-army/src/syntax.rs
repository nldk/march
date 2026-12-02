//! The army language as the editor reads and writes it — every keyword and
//! field name in one place, so following the language's exact names is a
//! change here only (spec §3 "Army"):
//!
//! ```text
//! army {
//!     template Infanterie {
//!         regiments = [[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade]]
//!         support = [engineer, recon]
//!         namesGroup = BEL_INF_01
//!     }
//!     division "1e Infanterie" { template = Infanterie; at = Province(6446); experience = 10%; equipment = 80% }
//!     division { template = Infanterie; at = Province(3220) }   // the next name from the name list
//!     airWing at State(6) { equipment = game.fighter_equipment_1; amount = 24 }
//!     production { equipment = game.infantry_equipment_1; factories = 3 }
//! }
//! ```
//!
//! [`army_text`] writes an [`ArmyStart`] in this form (the fallback of
//! "Edit the army" when the pack has no importer); [`crate::model`] reads it.

use march_gamepack::start::{
    AirWingStart, ArmyStart, DivisionStart, ProductionStart, TemplateStart,
};
use march_studio_inspector::model::text::quote;

/// The country setup construct (the army lives in it).
pub const SETUP: &str = "setup";
/// The block inside a country setup.
pub const ARMY: &str = "army";
pub const TEMPLATE: &str = "template";
pub const DIVISION: &str = "division";
pub const AIR_WING: &str = "airWing";
pub const PRODUCTION: &str = "production";

/// Template fields.
pub const REGIMENTS: &str = "regiments";
pub const SUPPORT: &str = "support";
pub const NAMES_GROUP: &str = "namesGroup";
/// Division fields.
pub const OF_TEMPLATE: &str = "template";
pub const AT: &str = "at";
pub const EXPERIENCE: &str = "experience";
pub const EQUIPMENT: &str = "equipment";
pub const MANPOWER: &str = "manpower";
pub const NAME_ORDER: &str = "nameOrder";
/// Air wing fields (the state is in the header: `airWing at State(6)`;
/// a `state = State(6)` field is read too).
pub const STATE: &str = "state";
pub const AMOUNT: &str = "amount";
pub const NAME: &str = "name";
/// Production fields.
pub const FACTORIES: &str = "factories";
pub const VARIANT: &str = "variant";

/// The prefix of the game's own objects (`game.fighter_equipment_1`).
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

/// An id of the game's (`game.infantry_equipment_1`); a design name
/// (`"Fokker D.XXI"`) is quoted.
pub fn game_ref(id: &str) -> String {
    if id.starts_with(GAME_PREFIX) {
        id.to_owned()
    } else if is_ident(id) {
        format!("{GAME_PREFIX}{id}")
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

/// A template as a block (`indent`: its own indentation).
pub fn template_text(t: &TemplateStart, indent: &str) -> String {
    let inner = format!("{indent}    ");
    let mut out = format!("{indent}{TEMPLATE} {} {{\n", name_text(&t.name));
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
    out.push_str(&format!("{indent}}}"));
    out
}

/// A division on one line.
pub fn division_text(d: &DivisionStart, indent: &str) -> String {
    let head = match &d.name {
        Some(n) => format!("{DIVISION} {}", quote(n)),
        None => DIVISION.to_owned(),
    };
    let mut fields = vec![
        format!("{OF_TEMPLATE} = {}", name_text(&d.template)),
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
    format!("{indent}{head} {{ {} }}", fields.join("; "))
}

pub fn air_wing_text(w: &AirWingStart, indent: &str) -> String {
    let mut fields = vec![
        format!("{EQUIPMENT} = {}", game_ref(&w.equipment)),
        format!("{AMOUNT} = {}", w.amount),
    ];
    if let Some(n) = &w.name {
        fields.push(format!("{NAME} = {}", quote(n)));
    }
    format!(
        "{indent}{AIR_WING} at {} {{ {} }}",
        state(w.state),
        fields.join("; ")
    )
}

pub fn production_text(p: &ProductionStart, indent: &str) -> String {
    let mut fields = vec![
        format!("{EQUIPMENT} = {}", game_ref(&p.equipment)),
        format!("{FACTORIES} = {}", p.factories),
    ];
    if let Some(v) = &p.variant {
        fields.push(format!("{VARIANT} = {}", quote(v)));
    }
    format!("{indent}{PRODUCTION} {{ {} }}", fields.join("; "))
}

/// The whole `army { … }` block at `indent` (its closing brace without a
/// newline after it). Verbatim Paradox parts become `paradox { … }`
/// blocks, kept as they are.
pub fn army_text(army: &ArmyStart, indent: &str) -> String {
    let inner = format!("{indent}    ");
    let mut parts: Vec<String> = Vec::new();
    parts.extend(army.templates.iter().map(|t| template_text(t, &inner)));
    parts.extend(army.divisions.iter().map(|d| division_text(d, &inner)));
    parts.extend(army.air_wings.iter().map(|w| air_wing_text(w, &inner)));
    parts.extend(army.production.iter().map(|p| production_text(p, &inner)));
    for v in &army.verbatim {
        let body: Vec<String> = v
            .lines()
            .map(|l| format!("{inner}    {}", l.trim_end()))
            .collect();
        parts.push(format!("{inner}paradox {{\n{}\n{inner}}}", body.join("\n")));
    }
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
        assert_eq!(game_ref("fighter_equipment_1"), "game.fighter_equipment_1");
        assert_eq!(game_ref("game.x"), "game.x");
        assert_eq!(game_ref("Fokker D.XXI"), "\"Fokker D.XXI\"");
        assert_eq!(strip_game("game.x"), "x");
        assert_eq!(
            regiments(&[vec!["a".into(), "a".into()], vec![], vec!["b".into()]]),
            "[[a, a], [b]]"
        );
    }
}
