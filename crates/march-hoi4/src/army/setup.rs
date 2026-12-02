//! The armies of a country setup (`setup BEL { army { … } }`): each `army`
//! — of the setup itself, in `at <date> { … }` and in `withDlc` /
//! `withoutDlc` sections, nested in any order — becomes its OOB files and
//! the changes to the country's history file that load them
//! ([`PatchStep`]s for the setup hook's [`march_ir::ir::FilePatch`]).
//!
//! In the history file, per part (land: `set_oob` / `oob`; air:
//! `set_air_oob`) an army has:
//! - the setup's own army: the game's registrations go (top level and every
//!   DLC branch) and the mod's is added for every player;
//! - `withDlc "X"` / `withoutDlc "X"`: the mod's registration in a
//!   `has_dlc` `if` after that (it wins for those players: a later
//!   `set_oob` replaces an earlier one);
//! - `at 1939.1.1`: the same in a date block of that date, after the
//!   game's own.
//!
//! Each carries forward: the game's re-sets of that part in later date
//! blocks go (spec §7), so the army holds at every later bookmark. For a
//! conditional army that is every player's re-set (the game's file can't
//! be split by DLC there); with a setup-level army as well, which is the
//! usual case, it changes nothing.

use super::lower::{ArmyCx, error, file_slug, lower_army, oob_name};
use super::replaced_keys;
use march_diagnostics::Diagnostic;
use march_gamepack::start::Date;
use march_ir::ir::{IrDecl, PatchStep};
use march_ir::{LoweringInput, OutputFile};
use march_pdx::patch::PatchOp;
use march_pdx::{PdxNode, PdxValue};

/// What a setup's armies add.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SetupArmies {
    /// `history/units/…` files.
    pub files: Vec<OutputFile>,
    /// Changes to the country's history file, in order.
    pub steps: Vec<PatchStep>,
    pub warnings: Vec<Diagnostic>,
}

/// A `withDlc` (`true`) / `withoutDlc` (`false`) around an army.
type DlcCondition = (String, bool);

/// The armies of the country setup `input.decl` for country `tag`.
pub fn setup_armies(input: &LoweringInput, tag: &str) -> Result<SetupArmies, Vec<Diagnostic>> {
    let mut out = SetupArmies::default();
    let mut errors = Vec::new();
    walk(input, tag, &input.decl, None, &[], &mut out, &mut errors);
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

fn walk(
    input: &LoweringInput,
    tag: &str,
    decl: &IrDecl,
    date: Option<Date>,
    conds: &[DlcCondition],
    out: &mut SetupArmies,
    errors: &mut Vec<Diagnostic>,
) {
    // The armies of this level first, then its sections: a section's army
    // must come after the setup's own (it replaces it for its players).
    for child in decl.children.iter().filter(|c| c.construct == "army") {
        army(input, tag, child, date, conds, out, errors);
    }
    for child in &decl.children {
        match child.construct.as_str() {
            "at" => match Date::parse(&child.generated_id) {
                Some(d) => walk(input, tag, child, Some(d), conds, out, errors),
                None => continue,
            },
            "withDlc" | "withoutDlc" => {
                let mut inner = conds.to_vec();
                inner.push((child.generated_id.clone(), child.construct == "withDlc"));
                walk(input, tag, child, date, &inner, out, errors);
            }
            _ => {}
        }
    }
}

fn variant(conds: &[DlcCondition]) -> Option<String> {
    let parts: Vec<String> = conds
        .iter()
        .map(|(dlc, with)| {
            let slug = file_slug(dlc);
            if *with { slug } else { format!("no_{slug}") }
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("_"))
}

/// `if = { limit = { has_dlc = "X" NOT = { has_dlc = "Y" } } … }` around
/// `effects`; `effects` as they are without conditions.
fn guarded(conds: &[DlcCondition], effects: Vec<PdxNode>) -> Vec<PdxNode> {
    if conds.is_empty() {
        return effects;
    }
    let limit: Vec<PdxNode> = conds
        .iter()
        .map(|(dlc, with)| {
            let has = PdxNode::new("has_dlc", PdxValue::Str(dlc.clone()));
            if *with {
                has
            } else {
                PdxNode::new("NOT", PdxValue::Block(vec![has]))
            }
        })
        .collect();
    let mut body = vec![PdxNode::new("limit", PdxValue::Block(limit))];
    body.extend(effects);
    vec![PdxNode::new("if", PdxValue::Block(body))]
}

fn army(
    input: &LoweringInput,
    tag: &str,
    decl: &IrDecl,
    date: Option<Date>,
    conds: &[DlcCondition],
    out: &mut SetupArmies,
    errors: &mut Vec<Diagnostic>,
) {
    let granted: Vec<String> = conds
        .iter()
        .filter(|(_, with)| *with)
        .map(|(d, _)| d.clone())
        .collect();
    let cx = ArmyCx {
        mod_id: &input.mod_id,
        tag,
        date,
        variant: variant(conds),
        granted_dlc: &granted,
        build: &input.build,
    };
    let lowered = match lower_army(decl, &input.loc, &cx) {
        Ok(l) => l,
        Err(e) => {
            errors.extend(e);
            return;
        }
    };
    if out
        .files
        .iter()
        .any(|f| lowered.files.iter().any(|g| g.path == f.path))
    {
        errors.push(error(
            "E1343",
            format!(
                "a second army for the same players and date (its files would be `{}`)",
                oob_name(&cx)
            ),
            decl.span,
        ));
        return;
    }
    out.files.extend(lowered.files);
    out.warnings.extend(lowered.warnings);
    let effects = lowered.effects;
    if effects.is_empty() {
        return;
    }
    let keys: Vec<Vec<String>> = replaced_keys(&effects)
        .into_iter()
        .map(|k| vec![k.to_string()])
        .collect();
    let step = |op: PatchOp, carry: Vec<Vec<String>>| PatchStep {
        within: Vec::new(),
        op,
        carry,
        carry_from: date.map(|d| d.to_string()),
        span: decl.span,
    };
    match date {
        Some(d) => out.steps.push(step(
            PatchOp::AppendDateBlock {
                date: d.to_string(),
                nodes: guarded(conds, effects),
            },
            keys,
        )),
        None if conds.is_empty() => {
            for key in keys {
                out.steps
                    .push(step(PatchOp::Remove { path: key.clone() }, vec![key]));
            }
            out.steps.push(step(PatchOp::Raw(effects), Vec::new()));
        }
        None => out
            .steps
            .push(step(PatchOp::Raw(guarded(conds, effects)), keys)),
    }
}
