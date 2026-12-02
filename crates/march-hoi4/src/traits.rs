//! Hook "trait": a mod-defined leader trait. Country leader traits (kind
//! `countryLeader`) go to `leader_traits = { <id> = { random = no
//! <modifiers> … } }` of common/country_leader/<mod_id>_traits.txt, with
//! their modifiers written in the trait as vanilla does
//! (country_leader/00_traits.txt); unit leader traits to common/unit_leader/
//! <mod_id>_traits.txt: `<id> = { type trait_type <skills> modifier = { … } }`
//! (the fields documented at the top of unit_leader/00_traits.txt). The
//! build merges the `leader_traits` wrappers (`Hoi4Pack::merge_depth`).
//! Code E1321: a field or bonus of the other family of traits.

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::PdxValue;

pub(crate) struct TraitHook;

/// Skill fields of unit leader traits and their game names.
const SKILLS: [(&str, &str); 6] = [
    ("attack", "attack_skill"),
    ("defense", "defense_skill"),
    ("planning", "planning_skill"),
    ("logistics", "logistics_skill"),
    ("maneuvering", "maneuvering_skill"),
    ("coordination", "coordination_skill"),
];

impl LoweringHook for TraitHook {
    /// Only `<id>` / `<id>_desc` reach the files.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let t = &input.decl;
        let id = &t.generated_id;
        let kind = field_ident(t, "kind", "country_leader");
        let error = |what: String, help: &str| {
            vec![Diagnostic::error("E1321", what, t.span).with_help(help.to_owned())]
        };
        let (dir, body) = if kind == "country_leader" {
            if let Some((field, _)) = SKILLS.iter().find(|(f, _)| field_int(t, f, 0) != 0) {
                return Err(error(
                    format!(
                        "`{field}` is a skill of army and navy leaders, not of a country leader trait"
                    ),
                    "remove it, or make it a unit leader trait (`kind = land`, `navy`, …)",
                ));
            }
            if field_ident(t, "traitType", "personality_trait") != "personality_trait" {
                return Err(error(
                    "`traitType` only applies to army and navy leader traits".into(),
                    "remove it",
                ));
            }
            let mut body = vec![kv("random", ident("no"))];
            body.extend(block_nodes(t, "modifiers").unwrap_or_default());
            body.extend(crate::bonus::bonuses(t).map_err(|e| vec![e])?);
            ("country_leader", body)
        } else {
            if let Some(c) = t.children.first() {
                return Err(error(
                    format!(
                        "`{}` only applies to country leader traits (vanilla army and navy leader traits have none)",
                        c.construct
                    ),
                    "remove it, or make it `kind = countryLeader`",
                ));
            }
            let mut body = vec![
                kv("type", ident(kind)),
                kv(
                    "trait_type",
                    ident(field_ident(t, "traitType", "personality_trait")),
                ),
            ];
            for (field, game) in SKILLS {
                let n = field_int(t, field, 0);
                if n != 0 {
                    body.push(kv(game, PdxValue::Int(n)));
                }
            }
            if let Some(nodes) = block_nodes(t, "modifiers") {
                body.push(block("modifier", nodes));
            }
            ("unit_leader", body)
        };
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!("common/{dir}/{}_traits.txt", input.mod_id),
                nodes: vec![block("leader_traits", vec![block(id, body)])],
            }],
            loc: name_and_desc(input, t),
            ..Default::default()
        })
    }
}
