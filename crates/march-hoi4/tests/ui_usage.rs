//! Counts how often vanilla HOI4 focus trees and events use each effect and
//! trigger (contract 2 §4.9: the Studio's `ui_*.toml` overlay entries were
//! chosen from this list). Reads the installed game; never copies its files.
//!
//! `cargo test -p march-hoi4 --test ui_usage -- --ignored --nocapture`

use march_diagnostics::FileId;
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

mod common;

/// Blocks whose content is conditions.
const TRIGGER_BLOCKS: &[&str] = &[
    "available",
    "bypass",
    "trigger",
    "limit",
    "allow_branch",
    "cancel_if_invalid",
    "allowed",
    "visible",
    "cancel",
    "AND",
    "OR",
    "NOT",
    "modifier",
    "ai_will_do",
    "ai_chance",
    "mean_time_to_happen",
    "is_triggered_only",
    "custom_trigger_tooltip",
    "count_triggers",
    "has_completed_focus",
];

/// Blocks whose content is effects.
const EFFECT_BLOCKS: &[&str] = &[
    "completion_reward",
    "select_effect",
    "immediate",
    "option",
    "hidden_effect",
    "effect",
    "custom_effect_tooltip",
    "if",
    "else_if",
    "else",
    "random_list",
];

#[derive(Default)]
struct Counts {
    effects: BTreeMap<String, usize>,
    triggers: BTreeMap<String, usize>,
}

fn walk(
    nodes: &[PdxNode],
    effect_ctx: bool,
    effects: &HashSet<String>,
    triggers: &HashSet<String>,
    out: &mut Counts,
) {
    for n in nodes {
        let key = n.key.as_str();
        if effect_ctx && effects.contains(key) {
            *out.effects.entry(key.to_owned()).or_default() += 1;
        } else if !effect_ctx && triggers.contains(key) {
            *out.triggers.entry(key.to_owned()).or_default() += 1;
        }
        if let PdxValue::Block(children) = &n.value {
            let ctx = if TRIGGER_BLOCKS.contains(&key) {
                false
            } else if EFFECT_BLOCKS.contains(&key) {
                true
            } else {
                effect_ctx
            };
            walk(children, ctx, effects, triggers, out);
        }
    }
}

fn read_dir_scripts(
    dir: &Path,
    root_effect_ctx: bool,
    docs: &(HashSet<String>, HashSet<String>),
    out: &mut Counts,
) {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    paths.sort();
    for p in paths {
        let bytes = std::fs::read(&p).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let (nodes, _) = march_pdx::reader::read_script(&text, FileId(0));
        walk(&nodes, root_effect_ctx, &docs.0, &docs.1, out);
    }
}

#[test]
#[ignore = "needs an installed game"]
fn count_vanilla_usage() {
    let Some(install) = common::real_install() else {
        return;
    };
    let read = |f: &str| std::fs::read_to_string(install.join("documentation").join(f)).unwrap();
    let docs = march_hoi4::parse_docs(
        &read("effects_documentation.md"),
        &read("triggers_documentation.md"),
    );
    let sets = (
        docs.effects
            .iter()
            .map(|e| e.game_name.clone())
            .collect::<HashSet<_>>(),
        docs.triggers
            .iter()
            .map(|t| t.game_name.clone())
            .collect::<HashSet<_>>(),
    );
    let mut counts = Counts::default();
    // Top level of focus files / event files is neither: blocks name the context.
    read_dir_scripts(
        &install.join("common/national_focus"),
        false,
        &sets,
        &mut counts,
    );
    read_dir_scripts(&install.join("events"), false, &sets, &mut counts);
    let mut e: Vec<_> = counts.effects.into_iter().collect();
    e.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut t: Vec<_> = counts.triggers.into_iter().collect();
    t.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    println!("EFFECTS ({}):", e.len());
    for (k, n) in e.iter().take(150) {
        println!("  {n:6} {k}");
    }
    println!("TRIGGERS ({}):", t.len());
    for (k, n) in t.iter().take(120) {
        println!("  {n:6} {k}");
    }
    assert!(!e.is_empty() && !t.is_empty());
}
