//! Bonus children of spirits and traits (packs/hoi4/lib/bonus.march):
//! `researchBonus` → one `research_bonus = { <category> = 0.2 … }`,
//! `equipmentBonus` → one `equipment_bonus = { <equipment> = { instant =
//! yes <stat> = … } … }`, each `targetedModifier for TAG` → `targeted_modifier
//! = { tag = TAG <modifiers> }`. Shapes of 1.20 common/ideas (army_spirits.txt,
//! argentina.txt) and common/country_leader/00_traits.txt. Code E1320: a
//! targeted modifier without its country.

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_ir::ir::{IrArg, IrDecl, IrScopeRef};
use march_pdx::{PdxNode, PdxValue};

fn children<'a>(d: &'a IrDecl, construct: &'a str) -> impl Iterator<Item = &'a IrDecl> {
    d.children.iter().filter(move |c| c.construct == construct)
}

/// A `Percent` field as written by the game (`-10%` → `-0.1`); `None` when 0.
fn percent(d: &IrDecl, field: &str) -> Option<PdxValue> {
    match &d.fields.get(field)?.node {
        IrArg::Const(v @ PdxValue::Fixed(f)) if f.0 != 0 => Some(v.clone()),
        IrArg::Const(v @ PdxValue::Int(i)) if *i != 0 => Some(v.clone()),
        _ => None,
    }
}

/// `buildCostIc` → `build_cost_ic`: the game's name of an equipment stat.
fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Fields of `equipmentBonus` that are not stats.
const NOT_STATS: [&str; 2] = ["equipment", "instant"];

/// The bonus entries of `d` (a spirit or trait), in this order:
/// `research_bonus`, `equipment_bonus`, `targeted_modifier`s.
pub(crate) fn bonuses(d: &IrDecl) -> Result<Vec<PdxNode>, Diagnostic> {
    let mut out = Vec::new();
    let research: Vec<PdxNode> = children(d, "researchBonus")
        .filter_map(|b| {
            let value = percent(b, "bonus")?;
            Some(kv(&field_ident(b, "category", ""), value))
        })
        .collect();
    if !research.is_empty() {
        out.push(block("research_bonus", research));
    }
    let equipment: Vec<PdxNode> = children(d, "equipmentBonus")
        .map(|b| {
            let mut stats = Vec::new();
            if field_bool(b, "instant", false) {
                stats.push(kv("instant", yes()));
            }
            for name in b.fields.keys().filter(|f| !NOT_STATS.contains(&f.as_str())) {
                if let Some(value) = percent(b, name) {
                    stats.push(kv(&snake_case(name), value));
                }
            }
            block(&field_ident(b, "equipment", ""), stats)
        })
        .collect();
    if !equipment.is_empty() {
        out.push(block("equipment_bonus", equipment));
    }
    for t in children(d, "targetedModifier") {
        let Some(IrScopeRef::Literal(tag)) = &t.for_target else {
            return Err(Diagnostic::error(
                "E1320",
                "a targeted modifier needs the country it applies against",
                t.span,
            )
            .with_help("write `targetedModifier for GER { modifiers { … } }`"));
        };
        let mut body = vec![kv("tag", ident(tag.clone()))];
        body.extend(block_nodes(t, "modifiers").unwrap_or_default());
        out.push(block("targeted_modifier", body));
    }
    Ok(out)
}
