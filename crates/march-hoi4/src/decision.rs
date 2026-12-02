//! Hook "decisionCategory": the category (common/decisions/categories/
//! <mod_id>_decision_categories.txt) and its decisions (common/decisions/
//! <mod_id>_decisions.txt, inside `<category id> = { … }`). Shapes follow
//! the 1.20 game files. Code E1317: `activation`/`timeout` on a decision
//! that is not a mission.

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::{IrArg, IrDecl, IrScopeRef};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxValue};

pub(crate) struct DecisionCategoryHook;

fn int(n: i64) -> PdxValue {
    PdxValue::Int(n)
}

/// The items of a `List` field (`[State(6), State(7)]` → `6 7`).
fn list(d: &IrDecl, field: &str) -> Vec<PdxNode> {
    match d.fields.get(field).map(|f| &f.node) {
        Some(IrArg::Const(PdxValue::Block(items))) => items.clone(),
        _ => Vec::new(),
    }
}

/// `target_array` values that hold states (the others hold countries).
const STATE_ARRAYS: [&str; 4] = [
    "core_states",
    "owned_states",
    "controlled_states",
    "owned_controlled_states",
];

fn target_error(d: &IrDecl, what: String, help: &str) -> Diagnostic {
    Diagnostic::error("E1319", what, d.span).with_help(help.to_owned())
}

/// The targeting entries of a targeted decision (common/decisions/
/// _documentation.md), in the order vanilla writes them: `state_target`,
/// `targets`, `target_array`, `targets_dynamic`, `target_non_existing`,
/// `on_map_mode`, `target_root_trigger`, `target_trigger`. E1319 when
/// they do not fit `target`.
fn targeting(d: &IrDecl) -> Result<Vec<PdxNode>, Diagnostic> {
    let target = field_ident(d, "target", "none");
    let states = list(d, "targetStates");
    let countries = list(d, "targetCountries");
    let mode = field_ident(d, "stateTarget", "yes");
    let array = field_ident(d, "targetArray", "none");
    let dynamic = field_bool(d, "targetsDynamic", false);
    let non_existing = field_bool(d, "targetNonExisting", false);
    let map_mode = field_ident(d, "mapMode", "decision_view_only");
    let root_if = trigger_clause(d, "targetRootIf");
    let target_if = trigger_clause(d, "targetIf");

    if target == "none" {
        let used = [
            (!states.is_empty()).then_some("targetStates"),
            (!countries.is_empty()).then_some("targetCountries"),
            (mode != "yes").then_some("stateTarget"),
            (array != "none").then_some("targetArray"),
            dynamic.then_some("targetsDynamic"),
            non_existing.then_some("targetNonExisting"),
            (map_mode != "decision_view_only").then_some("mapMode"),
            root_if.is_some().then_some("targetRootIf"),
            target_if.is_some().then_some("targetIf"),
        ];
        return match used.into_iter().flatten().next() {
            Some(what) => Err(target_error(
                d,
                format!("`{what}` only applies to a targeted decision"),
                "add `target = Country` or `target = State`",
            )),
            None => Ok(Vec::new()),
        };
    }
    let on_states = target == "state";
    let (kind, other) = if on_states {
        ("State", "Country")
    } else {
        ("Country", "State")
    };
    let wrong = |what: &str| {
        Err(target_error(
            d,
            format!("`{what}` does not fit a decision whose `target` is a {kind}"),
            &format!("use the {kind} form, or `target = {other}`"),
        ))
    };
    if on_states && !countries.is_empty() {
        return wrong("targetCountries");
    }
    if !on_states && !states.is_empty() {
        return wrong("targetStates");
    }
    if !on_states && mode != "yes" {
        return wrong("stateTarget");
    }
    if on_states && non_existing {
        return wrong("targetNonExisting");
    }
    if array != "none" && STATE_ARRAYS.contains(&array.as_str()) != on_states {
        return wrong("targetArray");
    }

    let mut out = Vec::new();
    if on_states {
        out.push(kv("state_target", ident(mode)));
    }
    let listed = if on_states { states } else { countries };
    let narrowed = !listed.is_empty() || array != "none";
    if !listed.is_empty() {
        out.push(block("targets", listed));
    }
    if array != "none" {
        out.push(kv("target_array", ident(array)));
    }
    if dynamic {
        out.push(kv("targets_dynamic", yes()));
    }
    if non_existing {
        out.push(kv("target_non_existing", yes()));
    }
    if map_mode != "decision_view_only" {
        out.push(kv("on_map_mode", ident(map_mode)));
    }
    if let Some(t) = root_if {
        out.push(block("target_root_trigger", t));
    }
    // A country decision is targeted by its `target_trigger` alone (182
    // vanilla decisions have nothing else): write one even when empty.
    match target_if {
        Some(t) => out.push(block("target_trigger", t)),
        None if !on_states && !narrowed => out.push(block("target_trigger", Vec::new())),
        None => {}
    }
    Ok(out)
}

/// One decision; `tag` (a game category extended `for` a country) goes
/// into its `allowed` as `original_tag`.
fn decision(d: &IrDecl, tag: Option<&IrScopeRef>) -> Result<PdxNode, Diagnostic> {
    let mission_days = field_int(d, "missionDays", 0);
    if mission_days <= 0 {
        let stray = [
            d.clauses
                .contains_key("activation")
                .then_some("activation (…)"),
            d.blocks.contains_key("timeout").then_some("timeout { … }"),
        ];
        if let Some(what) = stray.into_iter().flatten().next() {
            return Err(Diagnostic::error(
                "E1317",
                format!("`{what}` only applies to missions, and this decision is not one"),
                d.span,
            )
            .with_help("make it a mission with `missionDays = 30 days`"));
        }
    }
    let mut body = vec![kv(
        "icon",
        ident(field_ident(d, "icon", "generic_decision")),
    )];
    let priority = field_int(d, "priority", 0);
    if priority != 0 {
        body.push(kv("priority", int(priority)));
    }
    body.extend(targeting(d)?);
    let cost = field_int(d, "cost", 0);
    // Vanilla missions write no cost; other decisions always do.
    if mission_days <= 0 || cost != 0 {
        body.push(kv("cost", int(cost)));
    }
    if field_bool(d, "fireOnlyOnce", false) {
        body.push(kv("fire_only_once", yes()));
    }
    for (field, key) in [
        ("days", "days_remove"),
        ("reEnableAfter", "days_re_enable"),
        ("missionDays", "days_mission_timeout"),
    ] {
        let n = field_int(d, field, 0);
        if n > 0 {
            body.push(kv(key, int(n)));
        }
    }
    if mission_days > 0 && !field_bool(d, "isGood", true) {
        body.push(kv("is_good", ident("no")));
    }
    let mut allowed = Vec::new();
    if let Some(IrScopeRef::Literal(tag)) = tag {
        allowed.push(kv("original_tag", ident(tag.clone())));
    }
    allowed.extend(trigger_clause(d, "allowed").unwrap_or_default());
    if !allowed.is_empty() {
        body.push(block("allowed", allowed));
    }
    for (clause, key) in [
        ("visible", "visible"),
        ("available", "available"),
        ("activation", "activation"),
        ("cancelIf", "cancel_trigger"),
    ] {
        if let Some(t) = trigger_clause(d, clause) {
            body.push(block(key, t));
        }
    }
    for (name, key) in [
        ("modifiers", "modifier"),
        ("complete", "complete_effect"),
        ("remove", "remove_effect"),
        ("timeout", "timeout_effect"),
        ("onCancel", "cancel_effect"),
    ] {
        if let Some(nodes) = block_nodes(d, name) {
            body.push(block(key, nodes));
        }
    }
    body.push(block(
        "ai_will_do",
        vec![kv("factor", int(field_int(d, "aiWeight", 1)))],
    ));
    Ok(block(&d.generated_id, body))
}

impl LoweringHook for DecisionCategoryHook {
    /// Only `<id>` / `<id>_desc` reach the files, for the category and
    /// each decision.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let cat = &input.decl;
        let id = &cat.generated_id;
        let mut body = vec![kv("icon", ident(field_ident(cat, "icon", "generic")))];
        let picture = field_ident(cat, "picture", "none");
        if picture != "none" {
            let sprite = if picture.starts_with("GFX_") {
                picture
            } else {
                format!("GFX_decision_cat_picture_{picture}")
            };
            body.push(kv("picture", ident(sprite)));
        }
        let priority = field_int(cat, "priority", 0);
        if priority != 0 {
            body.push(kv("priority", int(priority)));
        }
        if field_bool(cat, "visibleWhenEmpty", false) {
            body.push(kv("visible_when_empty", yes()));
        }
        body.extend(allowed_block(cat, "allowed", "allowed"));
        if let Some(t) = trigger_clause(cat, "visible") {
            body.push(block("visible", t));
        }

        let mut loc = name_and_desc(input, cat);
        let mut decisions = Vec::new();
        let mut errors = Vec::new();
        for d in cat.children.iter().filter(|c| c.construct == "decision") {
            match decision(d, None) {
                Ok(node) => decisions.push(node),
                Err(e) => errors.push(e),
            }
            loc.extend(name_and_desc(input, d));
        }
        if !errors.is_empty() {
            return Err(errors);
        }

        let mut files = vec![OutputFile {
            path: format!(
                "common/decisions/categories/{}_decision_categories.txt",
                input.mod_id
            ),
            nodes: vec![block(id, body)],
        }];
        if !decisions.is_empty() {
            files.push(OutputFile {
                path: format!("common/decisions/{}_decisions.txt", input.mod_id),
                nodes: vec![block(id, decisions)],
            });
        }
        Ok(LoweringOutput {
            files,
            loc,
            ..Default::default()
        })
    }
}

/// Hook "extendCategory": decisions added to a game category, written
/// under its name in common/decisions/<mod_id>_decisions.txt (merged with
/// the mod's other decisions of that category). The category file is not
/// written: the category stays the game's.
pub(crate) struct ExtendCategoryHook;

impl LoweringHook for ExtendCategoryHook {
    /// Only each decision's `<id>` / `<id>_desc` reach the files.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let cat = &input.decl;
        let mut loc = Vec::new();
        let mut decisions = Vec::new();
        let mut errors = Vec::new();
        for d in cat.children.iter().filter(|c| c.construct == "decision") {
            match decision(d, cat.for_target.as_ref()) {
                Ok(node) => decisions.push(node),
                Err(e) => errors.push(e),
            }
            loc.extend(name_and_desc(input, d));
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let files = if decisions.is_empty() {
            Vec::new()
        } else {
            vec![OutputFile {
                path: format!("common/decisions/{}_decisions.txt", input.mod_id),
                nodes: vec![block(&cat.generated_id, decisions)],
            }]
        };
        Ok(LoweringOutput {
            files,
            loc,
            ..Default::default()
        })
    }
}
