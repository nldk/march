//! Writing the state layout (Studio part 5): each game state whose
//! provinces changed is patched (`provinces`, and the victory points and
//! province buildings of the provinces that left or came, at the top of
//! its history and in date blocks alike); each new state is a whole file
//! `history/states/<id>-<mod>_<Name>.txt` with localisation `STATE_<id>`;
//! the map files follow (crate::map_files).

use crate::states_layout::{MapFacts, StateLayout};
use crate::util::block;
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::LoweringHook;
use march_ir::ir::{
    BuildContext, FilePatch, IrArg, IrDecl, IrLoc, OutputFile, PatchStep, PatchTarget,
};
use march_ir::{LoweringInput, LoweringOutput};
use march_map::{ProvinceId, StateId};
use march_pdx::patch::{CondEval, PatchOp, apply, drop_later_resets};
use march_pdx::{PdxNode, PdxValue};
use std::collections::BTreeMap;
use std::path::Path;

/// What a province takes along when it changes state: `victory_points =
/// { p v }` and `buildings = { p = { … } }`, each with the date block it
/// is in (`None`: the top of the history).
type Carried = Vec<(Option<String>, PdxNode)>;

fn is_date(key: &str) -> bool {
    let parts: Vec<&str> = key.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn scalar_is(v: &PdxValue, p: ProvinceId) -> bool {
    match v {
        PdxValue::Int(i) => *i == p as i64,
        PdxValue::Ident(s) | PdxValue::Str(s) => s.trim() == p.to_string(),
        _ => false,
    }
}

/// The victory points and buildings of province `p` in a state file: at
/// the top of its history, in date blocks, and in `if` / `else_if` /
/// `else` branches there (each copied as an `if` whose limit says when
/// that branch runs).
fn carried(file: &[PdxNode], p: ProvinceId) -> Carried {
    let mut out = Vec::new();
    let history = file
        .iter()
        .filter(|n| n.key.eq_ignore_ascii_case("state"))
        .filter_map(|n| match &n.value {
            PdxValue::Block(b) => Some(b),
            _ => None,
        })
        .flat_map(|b| b.iter())
        .filter(|n| n.key.eq_ignore_ascii_case("history"))
        .filter_map(|n| match &n.value {
            PdxValue::Block(b) => Some(b),
            _ => None,
        });
    for body in history {
        let mut top = Vec::new();
        for n in body {
            if is_date(&n.key) {
                if let PdxValue::Block(inner) = &n.value {
                    let mut dated = Vec::new();
                    collect(inner, p, &mut dated);
                    out.extend(dated.into_iter().map(|d| (Some(n.key.clone()), d)));
                }
            } else {
                top.push(n.clone());
            }
        }
        let mut found = Vec::new();
        collect(&top, p, &mut found);
        out.extend(found.into_iter().map(|d| (None, d)));
    }
    out
}

/// [`carried`] in one block of history effects.
fn collect(nodes: &[PdxNode], p: ProvinceId, out: &mut Vec<PdxNode>) {
    // The limits of the branches before this one in an `if` chain.
    let mut before: Vec<Vec<PdxNode>> = Vec::new();
    for n in nodes {
        let key = n.key.to_ascii_lowercase();
        let PdxValue::Block(body) = &n.value else {
            before.clear();
            continue;
        };
        match key.as_str() {
            "if" | "else_if" | "else" => {
                if key == "if" {
                    before.clear();
                }
                let own: Vec<PdxNode> = body
                    .iter()
                    .find(|c| c.key.eq_ignore_ascii_case("limit"))
                    .and_then(|c| match &c.value {
                        PdxValue::Block(l) => Some(l.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let mut inner = Vec::new();
                for c in body.iter().filter(|c| !c.key.eq_ignore_ascii_case("limit")) {
                    own_node(c, p, &mut inner);
                }
                if !inner.is_empty() {
                    let mut limit: Vec<PdxNode> =
                        before.iter().map(|l| block("NOT", l.clone())).collect();
                    if key != "else" {
                        limit.extend(own.iter().cloned());
                    }
                    let mut b = vec![block("limit", limit)];
                    b.extend(inner);
                    out.push(block("if", b));
                }
                if key == "else" {
                    before.clear();
                } else {
                    before.push(own);
                }
            }
            _ => {
                before.clear();
                own_node(n, p, out);
            }
        }
    }
}

/// `victory_points = { p v }` itself, or `buildings = { p = { … } }` with
/// only `p`'s block.
fn own_node(n: &PdxNode, p: ProvinceId, out: &mut Vec<PdxNode>) {
    let PdxValue::Block(body) = &n.value else {
        return;
    };
    if n.key.eq_ignore_ascii_case("victory_points")
        && body
            .first()
            .is_some_and(|f| f.key.is_empty() && scalar_is(&f.value, p))
    {
        out.push(n.clone());
    } else if n.key.eq_ignore_ascii_case("buildings") {
        for c in body {
            if c.key.trim() == p.to_string() {
                out.push(block("buildings", vec![c.clone()]));
            }
        }
    }
}

/// Reads a game file's script (UTF-8, else Latin-1), without a BOM.
fn read_file(path: &Path) -> Vec<PdxNode> {
    crate::game::read_text(path)
        .map(|t| march_pdx::reader::read_script(&t, FileId(0)).0)
        .unwrap_or_default()
}

/// The carried content of every moved province, from its game state's
/// file.
fn moved_content(map: &MapFacts, layout: &StateLayout) -> BTreeMap<ProvinceId, Carried> {
    let mut files: BTreeMap<StateId, Vec<PdxNode>> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for (p, from, _) in &layout.moved {
        let file = files.entry(*from).or_insert_with(|| {
            map.state_files
                .get(from)
                .map(|(_, path)| read_file(path))
                .unwrap_or_default()
        });
        out.insert(*p, carried(file, *p));
    }
    out
}

/// No DLC branches in a file the build makes itself.
struct Plain;

impl CondEval for Plain {
    fn is_dlc_branch(&self, _limit: &[PdxNode]) -> bool {
        false
    }
    fn takes(&self, _limit: &[PdxNode]) -> bool {
        false
    }
}

/// The block at `within`, created at the end when missing.
fn subtree<'a>(nodes: &'a mut Vec<PdxNode>, within: &[String]) -> &'a mut Vec<PdxNode> {
    let Some((first, rest)) = within.split_first() else {
        return nodes;
    };
    let i = match nodes
        .iter()
        .position(|n| n.key.eq_ignore_ascii_case(first) && matches!(n.value, PdxValue::Block(_)))
    {
        Some(i) => i,
        None => {
            nodes.push(PdxNode::new(first.clone(), PdxValue::Block(Vec::new())));
            nodes.len() - 1
        }
    };
    match &mut nodes[i].value {
        PdxValue::Block(inner) => subtree(inner, rest),
        _ => unreachable!("a block"),
    }
}

/// Applies patch steps as the build applies them to a game file.
fn apply_steps(nodes: &mut Vec<PdxNode>, steps: &[PatchStep]) {
    for step in steps {
        let scope = subtree(nodes, &step.within);
        apply(scope, std::slice::from_ref(&step.op), &Plain);
        let from = step.carry_from.as_deref().unwrap_or("1.1.1");
        for c in &step.carry {
            drop_later_resets(scope, c, from);
        }
    }
}

fn path(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| k.to_string()).collect()
}

fn province_list(ps: &[ProvinceId]) -> PdxValue {
    PdxValue::Block(
        ps.iter()
            .map(|p| PdxNode::bare(PdxValue::Int(*p as i64)))
            .collect(),
    )
}

/// The carried nodes put into a history: top-level ones first (one
/// `buildings` block), then date blocks by date.
fn history_nodes(carried: &[(Option<String>, PdxNode)]) -> Vec<PdxNode> {
    let mut top = Vec::new();
    let mut buildings = Vec::new();
    let mut dated: BTreeMap<(u32, u32, u32), (String, Vec<PdxNode>)> = BTreeMap::new();
    for (date, node) in carried {
        match date {
            None if node.key == "buildings" => {
                if let PdxValue::Block(b) = &node.value {
                    buildings.extend(b.iter().cloned());
                }
            }
            None => top.push(node.clone()),
            Some(d) => {
                let key: Vec<u32> = d.split('.').filter_map(|x| x.parse().ok()).collect();
                let k = (
                    key.first().copied().unwrap_or(0),
                    key.get(1).copied().unwrap_or(0),
                    key.get(2).copied().unwrap_or(0),
                );
                dated
                    .entry(k)
                    .or_insert_with(|| (d.clone(), Vec::new()))
                    .1
                    .push(node.clone());
            }
        }
    }
    if !buildings.is_empty() {
        top.push(block("buildings", buildings));
    }
    for (_, (date, nodes)) in dated {
        top.push(block(&date, nodes));
    }
    top
}

/// The patch of a changed game state.
fn game_state_patch(
    id: StateId,
    map: &MapFacts,
    layout: &StateLayout,
    content: &BTreeMap<ProvinceId, Carried>,
    span: Span,
) -> FilePatch {
    let history = path(&["state", "history"]);
    let mut steps = vec![PatchStep {
        within: path(&["state"]),
        op: PatchOp::Set {
            path: path(&["provinces"]),
            value: province_list(&layout.provinces_of(map, id)),
        },
        carry: Vec::new(),
        carry_from: None,
        span,
    }];
    let mut step = |within: &[String], op: PatchOp| {
        steps.push(PatchStep {
            within: within.to_vec(),
            op,
            carry: Vec::new(),
            carry_from: None,
            span,
        })
    };
    for (p, from, to) in &layout.moved {
        if *from == id && *to != id {
            step(
                &history,
                PatchOp::RemoveEverywhere {
                    path: path(&["victory_points"]),
                    first: Some(PdxValue::Int(*p as i64)),
                },
            );
            step(
                &history,
                PatchOp::RemoveEverywhere {
                    path: vec!["buildings".into(), p.to_string()],
                    first: None,
                },
            );
        }
    }
    for (p, _, to) in &layout.moved {
        if *to != id {
            continue;
        }
        let Some(carried) = content.get(p) else {
            continue;
        };
        let mut dated: BTreeMap<String, Vec<PdxNode>> = BTreeMap::new();
        for (date, node) in carried {
            match date {
                Some(d) => dated.entry(d.clone()).or_default().push(node.clone()),
                None if node.key == "buildings" => {
                    let PdxValue::Block(b) = &node.value else {
                        continue;
                    };
                    for prov in b {
                        let PdxValue::Block(levels) = &prov.value else {
                            continue;
                        };
                        for l in levels {
                            step(
                                &history,
                                PatchOp::Set {
                                    path: vec!["buildings".into(), prov.key.clone(), l.key.clone()],
                                    value: l.value.clone(),
                                },
                            );
                        }
                    }
                }
                None => step(&history, PatchOp::Raw(vec![node.clone()])),
            }
        }
        for (date, nodes) in dated {
            step(&history, PatchOp::AppendDateBlock { date, nodes });
        }
    }
    FilePatch {
        // The file the layout read (after a variant's mods).
        target: match map.state_files.get(&id) {
            Some((rel, _)) => PatchTarget::File(rel.clone()),
            None => PatchTarget::State(id),
        },
        steps,
        span,
    }
}

/// The text of a `String` field: the checker's localisation of it, else
/// the constant.
fn field_text(decl: &IrDecl, loc: &[IrLoc], field: &str) -> Option<(String, Span)> {
    let typed = decl.fields.get(field)?;
    let key = match &typed.node {
        IrArg::Const(PdxValue::Ident(k) | PdxValue::Str(k)) => k.clone(),
        _ => return None,
    };
    match loc.iter().find(|l| l.key == key) {
        Some(l) => Some((l.text.clone(), l.span)),
        None => Some((key, typed.span)),
    }
}

/// A new state's file and its localisation.
fn new_state_file(
    decl: &IrDecl,
    loc: &[IrLoc],
    mod_id: &str,
    build: &BuildContext,
    provinces: &[ProvinceId],
    carried: &[(Option<String>, PdxNode)],
) -> Result<(OutputFile, Vec<IrLoc>), Vec<Diagnostic>> {
    let id = decl.generated_id.clone();
    let mut body = vec![
        PdxNode::new("id", PdxValue::Int(id.parse().unwrap_or(0))),
        PdxNode::new("name", PdxValue::Str(format!("STATE_{id}"))),
        PdxNode::new("manpower", PdxValue::Int(0)),
        PdxNode::new("provinces", province_list(provinces)),
        block("history", history_nodes(carried)),
    ];
    // Everything a state setup takes, applied as on a game state's file.
    let setup = crate::setup::SetupHook.lower(&LoweringInput {
        decl: decl.clone(),
        loc: loc.to_vec(),
        mod_id: mod_id.to_owned(),
        build: build.clone(),
    })?;
    let mut file = vec![block("state", std::mem::take(&mut body))];
    for p in &setup.patches {
        apply_steps(&mut file, &p.steps);
    }
    let name = build
        .game_object("State", &id)
        .and_then(|o| o.get("march_name"))
        .cloned()
        .unwrap_or_else(|| "State".into());
    let mut out_loc = setup.loc;
    // Without `name` (W1393) the MARCH name, so the game shows a name
    // rather than `STATE_<id>`.
    let (text, span) = field_text(decl, loc, "name").unwrap_or((name.clone(), decl.span));
    out_loc.push(IrLoc {
        key: format!("STATE_{id}"),
        text,
        span,
    });
    Ok((
        OutputFile {
            path: format!("history/states/{id}-{mod_id}_{name}.txt"),
            nodes: file,
        },
        out_loc,
    ))
}

/// The output of the layout: patches of changed game states, new state
/// files with their localisation, and the map files that changed.
pub(crate) fn lower_layout(
    decls: &[(&IrDecl, &[IrLoc])],
    mod_id: &str,
    build: &BuildContext,
    map: &MapFacts,
    layout: &StateLayout,
) -> Result<LoweringOutput, Vec<Diagnostic>> {
    let mut out = LoweringOutput::default();
    let content = moved_content(map, layout);
    let fallback = decls
        .first()
        .map(|(d, _)| d.span)
        .unwrap_or(Span::new(FileId(0), 0, 0));
    let span_of = |id: StateId| -> Span {
        decls
            .iter()
            .find(|(d, _)| {
                matches!(d.construct.as_str(), "setup" | "state")
                    && d.generated_id == id.to_string()
            })
            .or_else(|| {
                // The declaration that took one of its provinces.
                let to = layout.moved.iter().find(|(_, from, _)| *from == id)?.2;
                decls.iter().find(|(d, _)| d.generated_id == to.to_string())
            })
            .map(|(d, _)| d.span)
            .unwrap_or(fallback)
    };
    for id in &layout.changed {
        out.patches
            .push(game_state_patch(*id, map, layout, &content, span_of(*id)));
    }
    let mut errors = Vec::new();
    for n in &layout.new_states {
        let Some((decl, loc)) = decls
            .iter()
            .find(|(d, _)| d.construct == "state" && d.generated_id == n.id.to_string())
        else {
            continue;
        };
        let carried: Carried = n
            .provinces
            .iter()
            .filter_map(|p| content.get(p))
            .flatten()
            .cloned()
            .collect();
        match new_state_file(decl, loc, mod_id, build, &n.provinces, &carried) {
            Ok((file, loc)) => {
                out.files.push(file);
                out.loc.extend(loc);
            }
            Err(e) => errors.extend(e),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    out.files
        .extend(crate::map_files::files(build, map, layout));
    Ok(out)
}
