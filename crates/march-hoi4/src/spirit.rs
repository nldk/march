//! Hook "spirit": one national spirit in `ideas = { country = { … } }`
//! (or `hidden_ideas`) of `common/ideas/<mod_id>_ideas.txt`. The build
//! merges the wrappers of all spirits (`Hoi4Pack::merge_depth`).

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::{LoweringInput, LoweringOutput, OutputFile};

pub(crate) struct SpiritHook;

impl LoweringHook for SpiritHook {
    /// Only `<id>` / `<id>_desc` reach the files.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let decl = &input.decl;
        let id = &decl.generated_id;
        let mut body = vec![kv(
            "picture",
            ident(field_ident(decl, "picture", "generic_production_bonus")),
        )];
        body.extend(allowed_block(decl, "allowed", "allowed"));
        for (clause, key) in [
            ("allowedCivilWar", "allowed_civil_war"),
            ("available", "available"),
            ("visible", "visible"),
            ("cancelIf", "cancel"),
        ] {
            if let Some(t) = trigger_clause(decl, clause) {
                body.push(block(key, t));
            }
        }
        if let Some(nodes) = block_nodes(decl, "modifiers") {
            body.push(block("modifier", nodes));
        }
        body.extend(crate::bonus::bonuses(decl).map_err(|e| vec![e])?);
        for (name, key) in [("onAdd", "on_add"), ("onRemove", "on_remove")] {
            if let Some(nodes) = block_nodes(decl, name) {
                body.push(block(key, nodes));
            }
        }
        let category = if field_bool(decl, "hidden", false) {
            "hidden_ideas"
        } else {
            "country"
        };
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!("common/ideas/{}_ideas.txt", input.mod_id),
                nodes: vec![block("ideas", vec![block(category, vec![block(id, body)])])],
            }],
            loc: name_and_desc(input, decl),
            ..Default::default()
        })
    }
}
