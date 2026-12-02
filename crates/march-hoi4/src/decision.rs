//! Hook "decisionCategory": the category (common/decisions/categories/
//! <mod_id>_decision_categories.txt) and its decisions (common/decisions/
//! <mod_id>_decisions.txt, inside `<category id> = { … }`). Shapes follow
//! the 1.20 game files. Code E1317: `activation`/`timeout` on a decision
//! that is not a mission.

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::IrDecl;
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxValue};

pub(crate) struct DecisionCategoryHook;

fn int(n: i64) -> PdxValue {
    PdxValue::Int(n)
}

fn decision(d: &IrDecl) -> Result<PdxNode, Diagnostic> {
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
    for (clause, key) in [
        ("allowed", "allowed"),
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
            match decision(d) {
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
        Ok(LoweringOutput { files, loc })
    }
}
