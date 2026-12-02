//! Hook "onAction": `on <name> { … }` → `on_actions = { <on_action> = {
//! effect = { … } random_events = { … } } }` in
//! common/on_actions/<mod_id>_on_actions.txt. The build merges every
//! lowering's `on_actions` wrapper, and the blocks of one on_action, into
//! one (`Hoi4Pack::merge_depth`), after the start-of-game effects of
//! `extend var` defaults (pack.toml `[startup]`) and characters.
//!
//! The declaration's generated ID is the game name (`name object
//! OnAction`); `for BEL` on `daily`/`weekly`/`monthly` makes it the
//! country's own on_action (`on_daily_BEL`, 1.20
//! common/on_actions/_documentation.md `on_daily_TAG`). Codes: E1370 a
//! `randomEvents` weight that is not a positive whole number, E1371 a
//! `for` country on another on_action.

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::{IrArg, IrBlock, IrScopeRef};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::PdxValue;

/// On_actions the game also runs per country, `<name>_<TAG>`.
const PER_COUNTRY: [&str; 3] = ["on_daily", "on_weekly", "on_monthly"];

pub(crate) struct OnActionHook;

impl LoweringHook for OnActionHook {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let d = &input.decl;
        let mut errors = Vec::new();
        let mut key = d.generated_id.clone();
        if let Some(IrScopeRef::Literal(tag)) = &d.for_target {
            if PER_COUNTRY.contains(&key.as_str()) {
                key = format!("{key}_{tag}");
            } else {
                errors.push(
                    Diagnostic::error(
                        "E1371",
                        format!("`{key}` runs for every country it concerns; it takes no `for` country"),
                        d.span,
                    )
                    .with_help(
                        "only `daily`, `weekly` and `monthly` have per-country on_actions; test the country in the body instead",
                    ),
                );
            }
        }
        let mut body = Vec::new();
        if let Some(effects) = block_nodes(d, "body").filter(|e| !e.is_empty()) {
            body.push(block("effect", effects));
        }
        if let Some(IrBlock::Entries(entries)) = d.blocks.get("randomEvents") {
            for e in entries {
                let ok = matches!(&e.key, IrArg::Const(PdxValue::Int(w)) if *w > 0);
                if !ok {
                    errors.push(
                        Diagnostic::error(
                            "E1370",
                            "a `randomEvents` weight must be a positive whole number",
                            e.span,
                        )
                        .with_help("write the relative chance of the event, e.g. `50 = MyEvent`"),
                    );
                }
            }
            if let Some(nodes) = block_nodes(d, "randomEvents").filter(|n| !n.is_empty()) {
                body.push(block("random_events", nodes));
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!("common/on_actions/{}_on_actions.txt", input.mod_id),
                nodes: vec![block("on_actions", vec![block(&key, body)])],
            }],
            ..Default::default()
        })
    }
}
