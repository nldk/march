//! Hook "opinionModifier": a mod-defined opinion modifier, written to
//! `opinion_modifiers = { <id> = { value decay days|months|years trade
//! min_trust max_trust target } }` of common/opinion_modifiers/
//! <mod_id>_opinion_modifiers.txt (the keys documented at the top of the
//! game's common/opinion_modifiers/00_opinion_modifiers.txt; vanilla
//! writes `target = yes` on its second `guarantee`), with localisation
//! `<id>`. The build merges the `opinion_modifiers` wrappers
//! (`Hoi4Pack::merge_depth`).
//!
//! Codes: E1380 more than one of `days`/`months`/`years`; W1380
//! `value = 0` (the modifier changes nothing).

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{Fixed, PdxValue};

pub(crate) struct OpinionModifierHook;

/// The duration fields; the game reads one.
const TIMERS: [&str; 3] = ["days", "months", "years"];

/// `min`/`max` defaults (packs/hoi4/lib/opinion.march): not written.
const MIN: i64 = -200;
const MAX: i64 = 200;

fn decay(decl: &march_ir::ir::IrDecl) -> i64 {
    match decl.fields.get("decay").map(|t| &t.node) {
        Some(march_ir::ir::IrArg::Const(PdxValue::Fixed(Fixed(f)))) => *f,
        Some(march_ir::ir::IrArg::Const(PdxValue::Int(i))) => i * 1000,
        _ => 0,
    }
}

impl LoweringHook for OpinionModifierHook {
    /// Only `<id>` reaches the files.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let m = &input.decl;
        let timers: Vec<&str> = TIMERS
            .into_iter()
            .filter(|t| field_int(m, t, 0) != 0)
            .collect();
        if timers.len() > 1 {
            let span = m.fields.get(timers[1]).map_or(m.span, |t| t.span);
            return Err(vec![
                Diagnostic::error(
                    "E1380",
                    format!(
                        "an opinion modifier lasts `{}` or `{}`, not both",
                        timers[0], timers[1]
                    ),
                    span,
                )
                .with_help("keep one of `days`, `months` and `years`".to_owned()),
            ]);
        }
        let mut body = vec![kv("value", PdxValue::Int(field_int(m, "value", 0)))];
        let d = decay(m);
        if d != 0 {
            body.push(kv("decay", fixed_or_int(d)));
        }
        if let Some(t) = timers.first() {
            body.push(kv(t, PdxValue::Int(field_int(m, t, 0))));
        }
        if field_bool(m, "trade", false) {
            body.push(kv("trade", yes()));
        }
        let min = field_int(m, "min", MIN);
        if min != MIN {
            body.push(kv("min_trust", PdxValue::Int(min)));
        }
        let max = field_int(m, "max", MAX);
        if max != MAX {
            body.push(kv("max_trust", PdxValue::Int(max)));
        }
        if field_bool(m, "target", false) {
            body.push(kv("target", yes()));
        }
        let mut loc = name_and_desc(input, m);
        loc.retain(|l| l.key == m.generated_id);
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!(
                    "common/opinion_modifiers/{}_opinion_modifiers.txt",
                    input.mod_id
                ),
                nodes: vec![block(
                    "opinion_modifiers",
                    vec![block(&m.generated_id, body)],
                )],
            }],
            loc,
            ..Default::default()
        })
    }

    /// W1380: `value = 0`.
    fn lint(&self, input: &LoweringInput) -> Vec<Diagnostic> {
        let m = &input.decl;
        if field_int(m, "value", 0) != 0 {
            return Vec::new();
        }
        let span = m.fields.get("value").map_or(m.span, |t| t.span);
        vec![
            Diagnostic::warning(
                "W1380",
                "an opinion modifier of `value = 0` changes nothing".to_owned(),
                span,
            )
            .with_help("give it a value other than 0".to_owned()),
        ]
    }
}
