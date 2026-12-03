//! Hook "technology" (packs/hoi4/lib/technology.march): new technologies
//! and changes to the game's (language gaps 2, track B).
//!
//! A new technology is written to `technologies = { <id> = { … } }` of
//! common/technologies/<mod_id>_technologies.txt in the shape of the 1.20
//! game files (common/technologies/infantry.txt): `enable_equipments`,
//! `enable_subunits`, `enable_equipment_modules`, `enable_building`, the
//! modifiers, the unit stat blocks, `dependencies`, `XOR`, `allow`,
//! `allow_branch`, `research_cost`, `start_year`, `folder = { name position
//! = { x y } }` (rows as numbers), `categories`, `on_research_complete`,
//! `ai_will_do`; localisation `<id>`, `<id>_desc`. Each technology it comes
//! `after` gets `path = { leads_to_tech = <id> research_cost_coeff = c }`:
//! the mod's own in the mod's file (merged into its block,
//! `Hoi4Pack::merge_depth`), the game's by a change to the game file that
//! defines it (`PatchTarget::Holder`).
//!
//! `extend technology T { … }` becomes changes within `technologies > T`
//! of the game file defining `T`: `=` sets, list `+=` / `-=` add or remove
//! items, `modifiers { k = v }` sets each key, `modifiers -= [k]` removes,
//! `stats for c { s = v }` sets `c > s`, `after += [x]` adds a path.
//!
//! Codes: E1350 folder missing or unknown; E1351 not reached from a
//! technology the research screen shows in its folder (and not `hidden`);
//! W1350 two technologies on one cell of a folder; E1352 a cycle in
//! `after`; E1353 unknown sub-unit or category of `stats for`; E1354 a
//! year that is no row of the folder (W1351 without the game's data: row
//! 0); E1355 a change `extend` cannot make (replacing or removing paths,
//! removing a building).

use crate::util::*;
use march_codegen::{key_text, lower_arg};
use march_diagnostics::{Diagnostic, Span};
use march_gamepack::LoweringHook;
use march_ir::ir::{
    EntryOp, FilePatch, IrBlock, IrDecl, IrEntry, IrModifier, IrScopeRef, OutputFile, PatchStep,
    PatchTarget,
};
use march_ir::{BuildContext, LoweringInput, LoweringOutput};
use march_pdx::patch::PatchOp;
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The game objects the hook reads (`GamePack::hook_object_kinds`).
pub(crate) const OBJECT_KINDS: &[&str] = &[
    "Technology",
    "TechFolder",
    "VisibleTechnology",
    "SubUnit",
    "UnitCategory",
];

/// The reference kind of technologies (`defines Technology`).
const KIND: &str = "Technology";
/// Where the game keeps its technologies.
const DIR: &str = "common/technologies";
/// `y` values from this on are years.
const FIRST_YEAR: i64 = 1900;

pub(crate) struct TechnologyHook;

impl LoweringHook for TechnologyHook {
    /// Only `<id>` and `<id>_desc` reach the files.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        if input.decl.form.is_plain() {
            lower_new(input)
        } else {
            lower_extend(input)
        }
    }

    fn lint(&self, input: &LoweringInput) -> Vec<Diagnostic> {
        year_unchecked(&input.decl, &input.build)
            .into_iter()
            .collect()
    }

    fn check_all(&self, decls: &[&IrDecl], build: &BuildContext) -> Vec<Diagnostic> {
        let techs: Vec<&IrDecl> = decls
            .iter()
            .copied()
            .filter(|d| d.form.is_plain() && d.construct == "technology")
            .collect();
        let mut out = cycles(&techs, build);
        out.extend(anchors(&techs, build));
        out.extend(cells(&techs, build));
        out
    }
}

// ---- reading the declaration ---------------------------------------------

fn value(arg: &march_ir::ir::IrArg) -> PdxValue {
    lower_arg(arg, &ctx())
}

/// The items of a `List` field (`after = [a, b]`), as game names.
fn items(d: &IrDecl, field: &str) -> Vec<String> {
    let Some(t) = d.fields.get(field) else {
        return Vec::new();
    };
    match value(&t.node) {
        PdxValue::Block(nodes) => nodes.iter().map(|n| key_text(&n.value)).collect(),
        v => vec![key_text(&v)],
    }
}

fn entries<'a>(d: &'a IrDecl, block: &str) -> &'a [IrEntry] {
    match d.blocks.get(block) {
        Some(IrBlock::Entries(e)) => e,
        _ => &[],
    }
}

fn span_of(d: &IrDecl, field: &str) -> Span {
    d.fields.get(field).map_or(d.span, |t| t.span)
}

/// The technologies `d` comes after, with their `research_cost_coeff`
/// (`after` items: 1; `afterCost` entries: theirs), each once.
fn predecessors(d: &IrDecl) -> Vec<(String, PdxValue)> {
    let mut out: Vec<(String, PdxValue)> = items(d, "after")
        .into_iter()
        .map(|t| (t, PdxValue::Int(1)))
        .collect();
    for e in entries(d, "after") {
        if e.op != EntryOp::Sub {
            out.push((key_text(&value(&e.key)), PdxValue::Int(1)));
        }
    }
    for e in entries(d, "afterCost") {
        let key = key_text(&value(&e.key));
        let coeff = e.value.as_ref().map_or(PdxValue::Int(1), value);
        match out.iter_mut().find(|(t, _)| *t == key) {
            Some(p) => p.1 = coeff,
            None => out.push((key, coeff)),
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|(t, _)| seen.insert(t.clone()));
    out
}

/// `folder` (`none`: not given).
fn folder(d: &IrDecl) -> Option<String> {
    Some(field_ident(d, "folder", "none")).filter(|f| f != "none")
}

/// Whether game data on research folders was loaded.
fn knows_folders(build: &BuildContext) -> bool {
    build.game_objects("TechFolder").next().is_some()
}

/// The folder's rows: year → row (`@1938 = 4`).
fn rows(build: &BuildContext, folder: &str) -> BTreeMap<i64, i64> {
    build
        .game_object("TechFolder", folder)
        .and_then(|p| p.get("rows"))
        .map(|r| {
            r.split_whitespace()
                .filter_map(|pair| {
                    let (y, row) = pair.split_once(':')?;
                    Some((y.parse().ok()?, row.parse().ok()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `y` as a row of `folder`: a year (1900 or later) through the folder's
/// rows (E1354 when it has none for that year), else the row itself.
/// Without game data a year is row 0 (W1351 from `lint`).
fn row(d: &IrDecl, folder: &str, build: &BuildContext) -> Result<i64, Diagnostic> {
    let y = field_int(d, "y", 0);
    if y < FIRST_YEAR || !knows_folders(build) {
        return Ok(if y < FIRST_YEAR { y } else { 0 });
    }
    let rows = rows(build, folder);
    if let Some(r) = rows.get(&y) {
        return Ok(*r);
    }
    let d = Diagnostic::error(
        "E1354",
        format!("`{folder}` has no row for the year {y}"),
        span_of(d, "y"),
    );
    Err(if rows.is_empty() {
        d.with_help(format!(
            "`{folder}` has no year rows in the game; give the row number (`y = 4`)"
        ))
    } else {
        let years: Vec<String> = rows.keys().map(|y| y.to_string()).collect();
        d.with_help(format!(
            "its years are {}; or give the row number (`y = 4`)",
            years.join(", ")
        ))
    })
}

/// W1351: a year without the game's data (written as row 0).
fn year_unchecked(d: &IrDecl, build: &BuildContext) -> Option<Diagnostic> {
    let y = field_int(d, "y", 0);
    (d.form.is_plain() && y >= FIRST_YEAR && folder(d).is_some() && !knows_folders(build)).then(
        || {
            Diagnostic::warning(
                "W1351",
                format!("the row of the year {y} is not known without the game's data"),
                span_of(d, "y"),
            )
            .with_help(
                "build with the game installed (it reads the folder's `@1938`-style rows), \
                 or give the row number (`y = 4`)",
            )
        },
    )
}

/// E1350: a technology shown on the research screen needs a folder the
/// game has.
fn check_folder(d: &IrDecl, build: &BuildContext) -> Result<Option<String>, Diagnostic> {
    let hidden = field_bool(d, "hidden", false);
    let Some(f) = folder(d) else {
        if hidden {
            return Ok(None);
        }
        return Err(Diagnostic::error(
            "E1350",
            "a technology on the research screen needs its `folder`",
            d.span,
        )
        .with_help(
            "add `folder = infantry_folder` (a research screen tab), or `hidden = true` for a \
             technology only granted by effects",
        ));
    };
    if knows_folders(build) && build.game_object("TechFolder", &f).is_none() {
        let known: Vec<&String> = build.game_objects("TechFolder").map(|(id, _)| id).collect();
        return Err(Diagnostic::error(
            "E1350",
            format!("the game has no research folder `{f}`"),
            span_of(d, "folder"),
        )
        .with_help(format!(
            "folders: {}",
            known
                .iter()
                .map(|k| k.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    Ok(Some(f))
}

// ---- writing --------------------------------------------------------------

/// `[a, b]` → `key = { a b }`.
fn list_node(key: &str, items: &[String]) -> PdxNode {
    block(
        key,
        items
            .iter()
            .map(|i| PdxNode::bare(ident(i.clone())))
            .collect(),
    )
}

/// `infantry_equipment` → `{ … }` items, or `None` when empty.
fn list_of(d: &IrDecl, field: &str, key: &str) -> Option<PdxNode> {
    let v = items(d, field);
    (!v.is_empty()).then(|| list_node(key, &v))
}

/// `path = { leads_to_tech = <to> research_cost_coeff = c }`.
fn path_node(to: &str, coeff: PdxValue) -> PdxNode {
    block(
        "path",
        vec![
            kv("leads_to_tech", ident(to)),
            kv("research_cost_coeff", coeff),
        ],
    )
}

/// `enable_building = { building = x level = n }`.
fn building_node(e: &IrEntry) -> PdxNode {
    block(
        "enable_building",
        vec![
            kv("building", ident(key_text(&value(&e.key)))),
            kv("level", e.value.as_ref().map_or(PdxValue::Int(1), value)),
        ],
    )
}

/// `buildCostIc` → `build_cost_ic`.
fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// A `stats for c { … }` child: (c, its stats as game keys, in source
/// order). E1353 for a sub-unit or category the game doesn't have.
fn stats_of(s: &IrDecl, build: &BuildContext) -> Result<(String, Vec<PdxNode>), Diagnostic> {
    let Some(IrScopeRef::Literal(target)) = &s.for_target else {
        return Err(Diagnostic::error(
            "E1353",
            "`stats` needs the sub-unit or category it changes",
            s.span,
        )
        .with_help("write `stats for category_light_infantry { softAttack = 5% }`"));
    };
    let known = build.game_objects("SubUnit").next().is_some()
        || build.game_objects("UnitCategory").next().is_some();
    if known
        && build.game_object("SubUnit", target).is_none()
        && build.game_object("UnitCategory", target).is_none()
    {
        return Err(Diagnostic::error(
            "E1353",
            format!("the game has no sub-unit or unit category `{target}`"),
            s.span,
        )
        .with_help(
            "name a sub-unit of common/units (`infantry`, `artillery_brigade`) or a category \
             of common/unit_tags (`category_light_infantry`, `category_all_armor`)",
        ));
    }
    let mut fields: Vec<_> = s.fields.iter().collect();
    fields.sort_by_key(|(_, t)| t.span.start);
    let stats = fields
        .into_iter()
        .map(|(name, t)| kv(&snake_case(name), value(&t.node)))
        .collect();
    Ok((target.clone(), stats))
}

fn clause_node(d: &IrDecl, clause: &str, key: &str) -> Option<PdxNode> {
    trigger_clause(d, clause).map(|nodes| block(key, nodes))
}

fn ai_node(d: &IrDecl) -> Option<PdxNode> {
    let t = d.fields.get("aiWeight")?;
    Some(block("ai_will_do", vec![kv("factor", value(&t.node))]))
}

/// A Holder patch on game technology `tech`: steps within its block.
fn holder(tech: &str, ops: Vec<PatchOp>, span: Span) -> FilePatch {
    let within = vec!["technologies".to_owned(), tech.to_owned()];
    FilePatch {
        target: PatchTarget::Holder {
            dir: DIR.into(),
            path: within.clone(),
        },
        steps: ops
            .into_iter()
            .map(|op| PatchStep {
                within: within.clone(),
                op,
                carry: Vec::new(),
                carry_from: None,
                span,
            })
            .collect(),
        span,
    }
}

fn lower_new(input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
    let d = &input.decl;
    let build = &input.build;
    let id = &d.generated_id;
    let mut errors = Vec::new();
    let folder = check_folder(d, build).unwrap_or_else(|e| {
        errors.push(e);
        None
    });
    let position = folder.as_ref().and_then(|f| {
        row(d, f, build)
            .map_err(|e| errors.push(e))
            .ok()
            .map(|y| (f.clone(), field_int(d, "x", 0), y))
    });
    let mut body = Vec::new();
    body.extend(list_of(d, "enables", "enable_equipments"));
    body.extend(list_of(d, "enablesUnits", "enable_subunits"));
    body.extend(list_of(
        d,
        "enablesEquipmentModules",
        "enable_equipment_modules",
    ));
    body.extend(entries(d, "enablesBuildings").iter().map(building_node));
    body.extend(block_nodes(d, "modifiers").unwrap_or_default());
    for s in d.children.iter().filter(|c| c.construct == "stats") {
        match stats_of(s, build) {
            Ok((target, stats)) => body.push(block(&target, stats)),
            Err(e) => errors.push(e),
        }
    }
    let deps = items(d, "dependencies");
    if !deps.is_empty() {
        body.push(block(
            "dependencies",
            deps.iter().map(|t| kv(t, PdxValue::Int(1))).collect(),
        ));
    }
    body.extend(list_of(d, "xor", "XOR"));
    body.extend(clause_node(d, "allowed", "allow"));
    body.extend(clause_node(d, "allowBranch", "allow_branch"));
    if let Some(t) = d.fields.get("cost") {
        body.push(kv("research_cost", value(&t.node)));
    }
    body.push(kv("start_year", PdxValue::Int(field_int(d, "year", 1936))));
    if let Some((f, x, y)) = &position {
        body.push(block(
            "folder",
            vec![
                kv("name", ident(f.clone())),
                block(
                    "position",
                    vec![kv("x", PdxValue::Int(*x)), kv("y", PdxValue::Int(*y))],
                ),
            ],
        ));
    }
    body.extend(list_of(d, "categories", "categories"));
    if let Some(effects) = block_nodes(d, "onResearchComplete").filter(|e| !e.is_empty()) {
        body.push(block("on_research_complete", effects));
    }
    body.extend(ai_node(d));
    if !errors.is_empty() {
        return Err(errors);
    }

    let path = format!("{DIR}/{}_technologies.txt", input.mod_id);
    let mut nodes = vec![block("technologies", vec![block(id, body)])];
    let mut patches = Vec::new();
    for (before, coeff) in predecessors(d) {
        let node = path_node(id, coeff);
        if build.is_declared(KIND, &before) {
            nodes.push(block("technologies", vec![block(&before, vec![node])]));
        } else {
            patches.push(holder(&before, vec![PatchOp::Raw(vec![node])], d.span));
        }
    }
    Ok(LoweringOutput {
        files: vec![OutputFile { path, nodes }],
        loc: name_and_desc(input, d),
        patches,
    })
}

// ---- extend technology T --------------------------------------------------

/// List fields of `extend` and their game keys.
const LISTS: [(&str, &str); 5] = [
    ("categories", "categories"),
    ("enables", "enable_equipments"),
    ("enablesUnits", "enable_subunits"),
    ("enablesEquipmentModules", "enable_equipment_modules"),
    ("xor", "XOR"),
];

fn cannot(msg: String, span: Span, help: &str) -> Diagnostic {
    Diagnostic::error("E1355", msg, span).with_help(help.to_owned())
}

fn lower_extend(input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
    let d = &input.decl;
    let build = &input.build;
    let tech = &d.generated_id;
    let mut errors = Vec::new();
    let mut ops = Vec::new();
    let set = |key: &str, v: PdxValue| PatchOp::Set {
        path: vec![key.to_owned()],
        value: v,
    };
    if let Some(t) = d.fields.get("cost") {
        ops.push(set("research_cost", value(&t.node)));
    }
    if let Some(t) = d.fields.get("year") {
        ops.push(set("start_year", value(&t.node)));
    }
    for (field, key) in LISTS {
        if d.fields.contains_key(field) {
            ops.push(set(key, list_node(key, &items(d, field)).value));
        }
        for e in entries(d, field) {
            let item = ident(key_text(&value(&e.key)));
            let path = vec![key.to_owned()];
            ops.push(match e.op {
                EntryOp::Sub => PatchOp::RemoveItem { path, item },
                _ => PatchOp::AddItem { path, item },
            });
        }
    }
    if d.fields.contains_key("dependencies") {
        let deps = items(d, "dependencies");
        ops.push(set(
            "dependencies",
            PdxValue::Block(deps.iter().map(|t| kv(t, PdxValue::Int(1))).collect()),
        ));
    }
    for e in entries(d, "dependencies") {
        let path = vec!["dependencies".to_owned(), key_text(&value(&e.key))];
        ops.push(match e.op {
            EntryOp::Sub => PatchOp::Remove { path },
            _ => PatchOp::Set {
                path,
                value: PdxValue::Int(1),
            },
        });
    }
    if d.fields.contains_key("after") || entries(d, "after").iter().any(|e| e.op == EntryOp::Sub) {
        errors.push(cannot(
            format!("`extend technology` cannot replace or remove the paths of `{tech}`"),
            span_of(d, "after"),
            "add paths with `after += [x]`; a path is removed by changing the game's file \
             in a `paradox { … }` block",
        ));
    }
    for e in entries(d, "enablesBuildings") {
        if e.op == EntryOp::Sub {
            errors.push(cannot(
                "`extend technology` cannot remove a building".into(),
                e.span,
                "add or raise buildings with `enablesBuildings { fuel_silo = 3 }`",
            ));
        } else {
            ops.push(PatchOp::Raw(vec![building_node(e)]));
        }
    }
    if let Some(IrBlock::Modifiers(mods)) = d.blocks.get("modifiers") {
        for m in mods {
            ops.push(match m {
                IrModifier::Set {
                    game_name, value, ..
                } => set(game_name, value.clone()),
                IrModifier::Remove { game_name, .. } => PatchOp::Remove {
                    path: vec![game_name.clone()],
                },
                IrModifier::Raw { .. } => {
                    PatchOp::Raw(march_codegen::lower_modifiers(std::slice::from_ref(m)))
                }
            });
        }
    }
    for s in d.children.iter().filter(|c| c.construct == "stats") {
        match stats_of(s, build) {
            Ok((target, stats)) => {
                for n in stats {
                    ops.push(PatchOp::Set {
                        path: vec![target.clone(), n.key],
                        value: n.value,
                    });
                }
            }
            Err(e) => errors.push(e),
        }
    }
    for (clause, key) in [("allowed", "allow"), ("allowBranch", "allow_branch")] {
        if let Some(n) = clause_node(d, clause, key) {
            ops.push(set(key, n.value));
        }
    }
    if let Some(effects) = block_nodes(d, "onResearchComplete") {
        ops.push(set("on_research_complete", PdxValue::Block(effects)));
    }
    if let Some(n) = ai_node(d) {
        ops.push(set("ai_will_do", n.value));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut patches = Vec::new();
    if !ops.is_empty() {
        patches.push(holder(tech, ops, d.span));
    }
    // `after += [x]`: a path from `x` to this game technology.
    let mut files = Vec::new();
    for (before, coeff) in predecessors(d) {
        let node = path_node(tech, coeff);
        if build.is_declared(KIND, &before) {
            files.push(OutputFile {
                path: format!("{DIR}/{}_technologies.txt", input.mod_id),
                nodes: vec![block("technologies", vec![block(&before, vec![node])])],
            });
        } else {
            patches.push(holder(&before, vec![PatchOp::Raw(vec![node])], d.span));
        }
    }
    Ok(LoweringOutput {
        files,
        loc: Vec::new(),
        patches,
    })
}

// ---- checks across the project's technologies -----------------------------

/// E1352: a technology that comes after itself.
fn cycles(techs: &[&IrDecl], build: &BuildContext) -> Vec<Diagnostic> {
    let by_id: HashMap<&str, &IrDecl> = techs
        .iter()
        .map(|d| (d.generated_id.as_str(), *d))
        .collect();
    let preds = |d: &IrDecl| -> Vec<String> {
        predecessors(d)
            .into_iter()
            .map(|(t, _)| t)
            .filter(|t| build.is_declared(KIND, t) && by_id.contains_key(t.as_str()))
            .collect()
    };
    let mut out = Vec::new();
    for d in techs {
        // A path back to `d` through the mod's technologies.
        let mut stack: Vec<(String, Vec<String>)> =
            preds(d).into_iter().map(|p| (p.clone(), vec![p])).collect();
        let mut seen = BTreeSet::new();
        while let Some((t, trail)) = stack.pop() {
            if t == d.generated_id {
                let mut names = vec![d.generated_id.clone()];
                names.extend(trail.iter().cloned());
                out.push(
                    Diagnostic::error(
                        "E1352",
                        format!(
                            "`{}` comes after itself: {}",
                            d.generated_id,
                            names.join(" after ")
                        ),
                        span_of(d, "after"),
                    )
                    .with_help("remove one of these `after` entries"),
                );
                break;
            }
            if !seen.insert(t.clone()) {
                continue;
            }
            if let Some(next) = by_id.get(t.as_str()) {
                for p in preds(next) {
                    let mut trail = trail.clone();
                    trail.push(p.clone());
                    stack.push((p, trail));
                }
            }
        }
    }
    out
}

/// E1351: a technology on the research screen must be reached, through
/// `after`, from a technology the screen shows in its folder.
fn anchors(techs: &[&IrDecl], build: &BuildContext) -> Vec<Diagnostic> {
    let by_id: HashMap<&str, &IrDecl> = techs
        .iter()
        .map(|d| (d.generated_id.as_str(), *d))
        .collect();
    let checks_game = build.game_objects("VisibleTechnology").next().is_some();
    let mut memo: HashMap<String, bool> = HashMap::new();
    let mut out = Vec::new();
    for d in techs {
        if field_bool(d, "hidden", false) {
            continue;
        }
        let Some(f) = folder(d) else { continue };
        if knows_folders(build) && build.game_object("TechFolder", &f).is_none() {
            continue;
        }
        let mut visiting = BTreeSet::new();
        if shown(d, &f, &by_id, build, checks_game, &mut memo, &mut visiting) {
            continue;
        }
        let mut examples: Vec<&str> = build
            .game_objects("VisibleTechnology")
            .filter(|(_, p)| {
                p.get("folders")
                    .is_some_and(|fs| fs.split_whitespace().any(|x| x == f))
            })
            .map(|(id, _)| id.as_str())
            .take(3)
            .collect();
        if examples.is_empty() {
            examples.push("<a technology of that folder>");
        }
        out.push(
            Diagnostic::error(
                "E1351",
                format!(
                    "the research screen would not show `{}`: nothing it shows in `{f}` leads to it",
                    d.generated_id
                ),
                if d.fields.contains_key("after") {
                    span_of(d, "after")
                } else {
                    d.span
                },
            )
            .with_help(format!(
                "add `after = [{}]` (a technology shown in `{f}`), or `hidden = true` for a \
                 technology only granted by effects",
                examples.join(", ")
            )),
        );
    }
    out
}

/// Whether `d` (folder `f`) is reached from a shown technology of `f`.
fn shown(
    d: &IrDecl,
    f: &str,
    by_id: &HashMap<&str, &IrDecl>,
    build: &BuildContext,
    checks_game: bool,
    memo: &mut HashMap<String, bool>,
    visiting: &mut BTreeSet<String>,
) -> bool {
    if let Some(v) = memo.get(&d.generated_id) {
        return *v;
    }
    if !visiting.insert(d.generated_id.clone()) {
        return false;
    }
    let mut ok = false;
    for (p, _) in predecessors(d) {
        ok = if let Some(pd) = by_id.get(p.as_str()) {
            !field_bool(pd, "hidden", false)
                && folder(pd).as_deref() == Some(f)
                && shown(pd, f, by_id, build, checks_game, memo, visiting)
        } else if build.is_declared(KIND, &p) {
            false
        } else if checks_game {
            build
                .game_object("VisibleTechnology", &p)
                .and_then(|props| props.get("folders"))
                .is_some_and(|fs| fs.split_whitespace().any(|x| x == f))
        } else {
            // Without game data a game technology counts as shown.
            true
        };
        if ok {
            break;
        }
    }
    visiting.remove(&d.generated_id);
    memo.insert(d.generated_id.clone(), ok);
    ok
}

/// W1350: two technologies on one cell of a folder (the game's first).
fn cells(techs: &[&IrDecl], build: &BuildContext) -> Vec<Diagnostic> {
    let mut taken: HashMap<(String, i64, i64), String> = HashMap::new();
    for (id, props) in build.game_objects("Technology") {
        for cell in props
            .get("cells")
            .map(|c| c.split_whitespace())
            .into_iter()
            .flatten()
        {
            let mut parts = cell.split(':');
            if let (Some(f), Some(Ok(x)), Some(Ok(y))) = (
                parts.next(),
                parts.next().map(str::parse::<i64>),
                parts.next().map(str::parse::<i64>),
            ) {
                taken
                    .entry((f.to_owned(), x, y))
                    .or_insert_with(|| id.clone());
            }
        }
    }
    let mut out = Vec::new();
    for d in techs {
        let Some(f) = folder(d) else { continue };
        if year_unchecked(d, build).is_some() {
            continue;
        }
        let Ok(y) = row(d, &f, build) else { continue };
        let x = field_int(d, "x", 0);
        match taken.get(&(f.clone(), x, y)) {
            Some(other) => out.push(
                Diagnostic::warning(
                    "W1350",
                    format!(
                        "`{}` is on the same cell of `{f}` as `{other}` (x {x}, row {y})",
                        d.generated_id
                    ),
                    if d.fields.contains_key("x") {
                        span_of(d, "x")
                    } else {
                        d.span
                    },
                )
                .with_help("the research screen draws one over the other; move one of them"),
            ),
            None => {
                taken.insert((f, x, y), d.generated_id.clone());
            }
        }
    }
    out
}
