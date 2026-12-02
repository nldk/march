//! Hook "character": one character in `characters = { … }` of
//! common/characters/<mod_id>_<TAG>.txt (<mod_id>_characters.txt without a
//! `for` tag), with its roles; `recruitAtStart` / `promoteAtStart` add
//! `recruit_character` / `promote_character` to the `on_startup` on-action
//! (common/on_actions/<mod_id>_on_actions.txt). Shapes follow the 1.20
//! game files. Code E1318: starting a character without a `for` tag, or
//! promoting one without a `countryLeader` role.

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::{IrArg, IrDecl, IrLoc, IrScopeRef};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxValue};

pub(crate) struct CharacterHook;

fn roles<'a>(c: &'a IrDecl, construct: &'a str) -> impl Iterator<Item = &'a IrDecl> {
    c.children.iter().filter(move |r| r.construct == construct)
}

/// `traits = { a b }` when the list is not empty.
fn traits(role: &IrDecl) -> Option<PdxNode> {
    match &role.fields.get("traits")?.node {
        IrArg::Const(PdxValue::Block(items)) if !items.is_empty() => {
            Some(block("traits", items.clone()))
        }
        _ => None,
    }
}

fn country_leader(role: &IrDecl) -> PdxNode {
    let mut body = vec![kv("ideology", ident(field_ident(role, "ideology", "")))];
    body.extend(traits(role));
    block("country_leader", body)
}

fn advisor(c: &IrDecl, role: &IrDecl, token: String) -> PdxNode {
    let mut body = vec![
        kv("slot", ident(field_ident(role, "slot", ""))),
        kv("idea_token", ident(token)),
        kv("cost", PdxValue::Int(field_int(role, "cost", 150))),
    ];
    let mut allowed = Vec::new();
    if let Some(IrScopeRef::Literal(tag)) = &c.for_target {
        allowed.push(kv("original_tag", ident(tag.clone())));
    }
    allowed.extend(trigger_clause(role, "allowed").unwrap_or_default());
    if !allowed.is_empty() {
        body.push(block("allowed", allowed));
    }
    for clause in ["available", "visible"] {
        if let Some(t) = trigger_clause(role, clause) {
            body.push(block(clause, t));
        }
    }
    body.extend(traits(role));
    for (name, key) in [("onAdd", "on_add"), ("onRemove", "on_remove")] {
        if let Some(nodes) = block_nodes(role, name) {
            body.push(block(key, nodes));
        }
    }
    let ai = field_int(role, "aiWeight", 0);
    if ai > 0 {
        body.push(block("ai_will_do", vec![kv("factor", PdxValue::Int(ai))]));
    }
    block("advisor", body)
}

/// `corps_commander`, `field_marshal`, `navy_leader`: traits, then skills.
fn commander(role: &IrDecl, key: &str, skills: &[(&str, &str)]) -> PdxNode {
    let mut body: Vec<PdxNode> = traits(role).into_iter().collect();
    for (field, game) in skills {
        body.push(kv(game, PdxValue::Int(field_int(role, field, 1))));
    }
    if let Some(t) = trigger_clause(role, "visible") {
        body.push(block("visible", t));
    }
    block(key, body)
}

const ARMY_SKILLS: [(&str, &str); 5] = [
    ("skill", "skill"),
    ("attack", "attack_skill"),
    ("defense", "defense_skill"),
    ("planning", "planning_skill"),
    ("logistics", "logistics_skill"),
];

const NAVY_SKILLS: [(&str, &str); 5] = [
    ("skill", "skill"),
    ("attack", "attack_skill"),
    ("defense", "defense_skill"),
    ("maneuvering", "maneuvering_skill"),
    ("coordination", "coordination_skill"),
];

/// The `idea_token` of each advisor role: the character ID, or
/// `<id>_<slot>` when it has several (tokens must be unique).
fn advisor_tokens(c: &IrDecl) -> Vec<String> {
    let advisors: Vec<&IrDecl> = roles(c, "advisor").collect();
    let id = &c.generated_id;
    if advisors.len() == 1 {
        return vec![id.clone()];
    }
    let mut out: Vec<String> = Vec::new();
    for a in advisors {
        let base = format!("{id}_{}", field_ident(a, "slot", ""));
        let mut token = base.clone();
        let mut n = 2;
        while out.contains(&token) {
            token = format!("{base}_{n}");
            n += 1;
        }
        out.push(token);
    }
    out
}

fn start_error(c: &IrDecl, what: &str, help: &str) -> Vec<Diagnostic> {
    vec![Diagnostic::error("E1318", what.to_owned(), c.span).with_help(help.to_owned())]
}

impl LoweringHook for CharacterHook {
    /// Only `<id>` reaches the files.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let c = &input.decl;
        let id = &c.generated_id;
        let tag = match &c.for_target {
            Some(IrScopeRef::Literal(tag)) => Some(tag.clone()),
            _ => None,
        };
        let recruit = field_bool(c, "recruitAtStart", false);
        let promote = field_bool(c, "promoteAtStart", false);
        let leaders: Vec<&IrDecl> = roles(c, "countryLeader").collect();
        if (recruit || promote) && tag.is_none() {
            return Err(start_error(
                c,
                "a character can only start in a country named by its `for` clause",
                "write `character Name for BEL { … }`",
            ));
        }
        if promote && leaders.is_empty() {
            return Err(start_error(
                c,
                "`promoteAtStart` makes the character party leader, but it has no `countryLeader` role",
                "add `countryLeader { ideology = … }`",
            ));
        }

        let portrait = ident(gfx(&field_ident(c, "portrait", "portrait_unknown")));
        let mut portraits = Vec::new();
        let has = |r: &str| roles(c, r).next().is_some();
        for (kind, present) in [
            ("civilian", !leaders.is_empty() || has("advisor")),
            ("army", has("corpsCommander") || has("fieldMarshal")),
            ("navy", has("navyLeader")),
        ] {
            if present {
                portraits.push(block(kind, vec![kv("large", portrait.clone())]));
            }
        }
        if portraits.is_empty() {
            portraits.push(block("civilian", vec![kv("large", portrait)]));
        }

        let mut body = vec![kv("name", ident(id.clone())), block("portraits", portraits)];
        if field_ident(c, "gender", "male") == "female" {
            body.push(kv("gender", ident("female")));
        }
        body.extend(leaders.iter().map(|r| country_leader(r)));
        for (role, token) in roles(c, "advisor").zip(advisor_tokens(c)) {
            body.push(advisor(c, role, token));
        }
        for (construct, key, skills) in [
            ("corpsCommander", "corps_commander", &ARMY_SKILLS),
            ("fieldMarshal", "field_marshal", &ARMY_SKILLS),
            ("navyLeader", "navy_leader", &NAVY_SKILLS),
        ] {
            for role in roles(c, construct) {
                body.push(commander(role, key, skills));
            }
        }

        let file = match &tag {
            Some(tag) => format!("common/characters/{}_{tag}.txt", input.mod_id),
            None => format!("common/characters/{}_characters.txt", input.mod_id),
        };
        let mut files = vec![OutputFile {
            path: file,
            nodes: vec![block("characters", vec![block(id, body)])],
        }];
        if let (Some(tag), true) = (&tag, recruit || promote) {
            let mut effects = Vec::new();
            if recruit {
                effects.push(kv("recruit_character", ident(id.clone())));
            }
            if promote {
                effects.push(kv("promote_character", ident(id.clone())));
            }
            files.push(OutputFile {
                path: format!("common/on_actions/{}_on_actions.txt", input.mod_id),
                nodes: vec![block(
                    "on_actions",
                    vec![block(
                        "on_startup",
                        vec![block("effect", vec![block(tag, effects)])],
                    )],
                )],
            });
        }

        let loc = crate::focus::field_text(&input.loc, c, "name")
            .map(|name| IrLoc {
                key: id.clone(),
                ..name
            })
            .into_iter()
            .collect();
        Ok(LoweringOutput {
            files,
            loc,
            ..Default::default()
        })
    }
}
