//! Hook "event": one `country_event`/`state_event`/… block with its options,
//! appended to `events/<mod_id>_events.txt` (preceded by `add_namespace`).
//! Codes: E1310 event scope type (or `news` on a non-country event) has no
//! HOI4 event kind.

use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::{IrDecl, IrScopeRef};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxValue};

pub(crate) struct EventHook;

/// Children (options, focuses) are lowered by their parent's hook; their own
/// hooks produce nothing.
pub(crate) struct ChildHook;

impl LoweringHook for ChildHook {
    fn lower(&self, _input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        Ok(LoweringOutput::default())
    }
}

fn event_kind(decl: &IrDecl) -> Result<&'static str, Diagnostic> {
    let scope = decl.for_scope.as_deref().unwrap_or("Country");
    let news = field_bool(decl, "news", false);
    let kind = match (scope, news) {
        ("Country", false) => "country_event",
        ("Country", true) => "news_event",
        ("State", false) => "state_event",
        ("Character", false) => "unit_leader_event",
        _ => "",
    };
    if kind.is_empty() {
        let what = if news {
            format!("news events must be for Country, not {scope}")
        } else {
            format!("HOI4 has no events for scope type {scope}")
        };
        return Err(Diagnostic::error("E1310", what, decl.span)
            .with_help("use `for Country`, `for State` or `for Character`"));
    }
    Ok(kind)
}

/// `tag = BEL` / `state = 6` for a `for` target.
fn target_check(decl: &IrDecl) -> Result<Option<PdxNode>, Diagnostic> {
    let Some(IrScopeRef::Literal(target)) = &decl.for_target else {
        return Ok(None);
    };
    let key = match decl.for_scope.as_deref().unwrap_or("Country") {
        "Country" => "tag",
        "State" => "state",
        other => {
            return Err(Diagnostic::error(
                "E1310",
                format!("events for {other} cannot name a target"),
                decl.span,
            ));
        }
    };
    Ok(Some(kv(key, ident(target.clone()))))
}

fn option(event_id: &str, n: usize, decl: &IrDecl) -> PdxNode {
    let mut nodes = vec![kv("name", ident(format!("{event_id}.option{n}")))];
    if let Some(t) = trigger_clause(decl, "when") {
        nodes.push(block("trigger", t));
    }
    let ai = field_int(decl, "aiChance", 0);
    if ai > 0 {
        nodes.push(block("ai_chance", vec![kv("base", PdxValue::Int(ai))]));
    }
    nodes.extend(block_nodes(decl, "body").unwrap_or_default());
    block("option", nodes)
}

impl LoweringHook for EventHook {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let decl = &input.decl;
        let id = &decl.generated_id;
        let kind = event_kind(decl).map_err(|d| vec![d])?;
        let check = target_check(decl).map_err(|d| vec![d])?;
        let hidden = field_bool(decl, "hidden", false);
        let mut loc = Vec::new();

        let mut nodes = vec![kv("id", ident(id.clone()))];
        for field in ["title", "desc"] {
            let key = format!("{id}.{field}");
            if loc_text(input, decl, field, &key, &mut loc).is_some() {
                nodes.push(kv(field, ident(key)));
            }
        }
        if !hidden {
            let picture = field_ident(decl, "picture", "report_event_generic_read_write");
            nodes.push(kv("picture", ident(gfx(&picture))));
        } else {
            nodes.push(kv("hidden", yes()));
        }
        let mtth = field_int(decl, "meanTimeToHappen", 0);
        if field_bool(decl, "triggeredOnly", true) && mtth <= 0 {
            nodes.push(kv("is_triggered_only", yes()));
        }
        if field_bool(decl, "fireOnlyOnce", false) {
            nodes.push(kv("fire_only_once", yes()));
        }
        if mtth > 0 {
            nodes.push(block(
                "mean_time_to_happen",
                vec![kv("days", PdxValue::Int(mtth))],
            ));
        }
        let mut trigger: Vec<PdxNode> = check.into_iter().collect();
        trigger.extend(trigger_clause(decl, "when").unwrap_or_default());
        if !trigger.is_empty() {
            nodes.push(block("trigger", trigger));
        }
        if let Some(effects) = block_nodes(decl, "immediate") {
            nodes.push(block("immediate", effects));
        }
        let options = decl.children.iter().filter(|c| c.construct == "option");
        for (i, child) in options.enumerate() {
            nodes.push(option(id, i + 1, child));
        }
        if let Some(effects) = block_nodes(decl, "after") {
            nodes.push(block("after", effects));
        }

        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!("events/{}_events.txt", input.mod_id),
                nodes: vec![
                    kv("add_namespace", ident(input.mod_id.clone())),
                    block(kind, nodes),
                ],
            }],
            loc,
            ..Default::default()
        })
    }
}
