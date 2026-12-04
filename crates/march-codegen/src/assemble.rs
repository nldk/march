//! Putting it together: hooks, output files, localisation and the source map.

use crate::functions::{FnBody, FnPlan};
use crate::lower::{LowerCtx, SNode, dedent, lower_effects_spanned, lower_trigger_spanned};
use crate::{CodegenInput, CodegenOutput, GeneratedFile, Item};
use march_diagnostics::{Diagnostic, Span};
use march_gamepack::{GamePack, LoweringHook, OutputKind};
use march_ir::construct::{ConstructRegistry, Lowering};
use march_ir::ir::{IrArg, IrDecl, IrEffect, IrLoc, OutputFile};
use march_ir::{BuildContext, LoweringInput, LoweringOutput};
use march_pdx::{LocFile, PdxNode, PdxValue, line_count, write_loc, write_script};
use march_project::paths::{SourceMap, SourceMapEntry};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// Generates all output files for one mod. See the crate docs.
pub fn generate(
    input: &CodegenInput,
    constructs: &ConstructRegistry,
    pack: &dyn GamePack,
) -> CodegenOutput {
    let ctx = LowerCtx::from_pack(pack);
    let mut diags = Vec::new();

    let decl_locs: Vec<(&IrDecl, &[IrLoc])> = input
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Decl { decl, loc } => Some((decl, loc.as_slice())),
            _ => None,
        })
        .collect();
    let decls: Vec<&IrDecl> = decl_locs.iter().map(|(d, _)| *d).collect();
    let (plan, plan_diags) = FnPlan::new(&input.functions, &decls);
    diags.extend(plan_diags);
    let build = build_with_declared(input, &decls, constructs, pack);
    check_all(&decls, constructs, pack, &build, &mut diags);

    let mut files: BTreeMap<String, FileAcc> = BTreeMap::new();
    let mut loc = LocAcc::default();
    let mut patches = Vec::new();
    for (hook, indices) in by_hook(&decls, constructs, pack) {
        let ds: Vec<(&IrDecl, &[IrLoc])> = indices.iter().map(|&i| decl_locs[i]).collect();
        let Some(first) = ds.first().map(|(d, _)| *d) else {
            continue;
        };
        match hook.lower_all(&ds, &input.mod_id, &build) {
            Ok(mut output) => {
                patches.append(&mut output.patches);
                add_output(&mut files, output, first.span, pack, &mut loc, &mut diags);
            }
            Err(d) => diags.extend(d),
        }
    }

    // First, so lowerings writing the same startup blocks (a pack's
    // start-of-game on-action) merge into it (`GamePack::merge_depth`).
    if let Some((path, nodes)) = startup_node(input, pack, &ctx) {
        let acc = files.entry(path).or_default();
        for node in &nodes {
            acc.push_spanned(node);
        }
    }

    for item in &input.items {
        match item {
            Item::Decl {
                decl,
                loc: decl_loc,
            } => {
                let Some((mut output, replaces_loc)) = lower_decl(
                    decl, decl_loc, input, &build, constructs, pack, &plan, &mut diags,
                )
                .map_err(|d| diags.extend(d))
                .ok() else {
                    continue;
                };
                if !replaces_loc {
                    loc.extend(decl_loc, &mut diags);
                }
                patches.append(&mut output.patches);
                add_output(&mut files, output, decl.span, pack, &mut loc, &mut diags);
            }
            Item::Lowered {
                output,
                loc: item_loc,
                span,
            } => {
                loc.extend(item_loc, &mut diags);
                add_output(
                    &mut files,
                    output.clone(),
                    *span,
                    pack,
                    &mut loc,
                    &mut diags,
                );
            }
            Item::Raw { path, text, span } => {
                if check_path(path, *span, &mut diags) {
                    files
                        .entry(path.clone())
                        .or_default()
                        .push_plain(PdxNode::raw(dedent(text)), Some(*span));
                }
            }
        }
    }

    for (name, body) in plan.scripted() {
        let span = input
            .functions
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.span);
        let (kind, children) = match body {
            FnBody::Effect(e) => (OutputKind::ScriptedEffects, lower_effects_spanned(e, &ctx)),
            FnBody::Trigger(t) => (OutputKind::ScriptedTriggers, lower_trigger_spanned(t, &ctx)),
        };
        files
            .entry(pack.output_path(&kind, &input.mod_id))
            .or_default()
            .push_spanned(&SNode::block(name, children, span));
    }

    loc.extend(&input.loc, &mut diags);
    let mut default_loc = None;
    if !loc.entries.is_empty() {
        let mut languages = vec![(input.default_language.clone(), None)];
        languages.extend(
            input
                .translations
                .iter()
                .filter(|t| t.language != input.default_language)
                .map(|t| (t.language.clone(), Some(&t.entries))),
        );
        for (language, translated) in languages {
            let entries = loc
                .entries
                .iter()
                .map(|e| {
                    let text = translated
                        .and_then(|t| t.get(&e.key))
                        .unwrap_or(&e.text)
                        .clone();
                    (e.key.clone(), text)
                })
                .collect();
            let path = pack.output_path(
                &OutputKind::Localisation {
                    language: language.clone(),
                },
                &input.mod_id,
            );
            let acc = files.entry(path).or_default();
            let file = LocFile { language, entries };
            if translated.is_none() {
                default_loc = Some(file.clone());
            }
            acc.loc = Some(file);
            acc.map = loc
                .entries
                .iter()
                .enumerate()
                .map(|(i, e)| (i + 2, e.span))
                .collect();
        }
    }

    let mut source_map = SourceMap::default();
    let mut out_files = Vec::new();
    for (path, acc) in files {
        let bytes = match &acc.loc {
            Some(loc) => write_loc(loc),
            None => write_script(&acc.nodes).into_bytes(),
        };
        let mut last = None;
        for (line, span) in acc.map {
            let Some(src_file) = input.files.get(&span.file) else {
                continue;
            };
            if last == Some((line, span)) {
                continue;
            }
            last = Some((line, span));
            source_map.entries.push(SourceMapEntry {
                out_file: path.clone(),
                out_line: line as u32,
                src_file: src_file.clone(),
                src_start: span.start,
                src_end: span.end,
            });
        }
        out_files.push(GeneratedFile { path, bytes });
    }

    CodegenOutput {
        files: out_files,
        source_map,
        functions: plan.decisions().clone(),
        loc: default_loc,
        patches,
        diagnostics: diags,
    }
}

/// The start-of-game initialiser of `extend` variables with a non-zero
/// default: per scope type (in declaration order) the pack's
/// `every_effect` over `set` effects, nested in the pack's
/// [`StartupEffects`](march_gamepack::StartupEffects) blocks. `None` when
/// nothing needs setting or the pack cannot run startup effects (the
/// checker reported E0311 then).
fn startup_node(
    input: &CodegenInput,
    pack: &dyn GamePack,
    ctx: &LowerCtx,
) -> Option<(String, Vec<SNode>)> {
    let vars: Vec<_> = input.vars.iter().filter(|v| v.needs_init()).collect();
    let startup = pack.startup_effects(&input.mod_id)?;
    let mut groups: Vec<(&str, Vec<IrEffect>)> = Vec::new();
    for v in vars {
        let value = match &v.default {
            // Variables are numbers: `true` is 1.
            IrArg::Const(PdxValue::Ident(s)) if s == "yes" => IrArg::Const(PdxValue::Int(1)),
            other => other.clone(),
        };
        let set = IrEffect::SetVar {
            name: v.name.clone(),
            value,
            span: v.span,
        };
        match groups.iter_mut().find(|(s, _)| *s == v.scope) {
            Some((_, effects)) => effects.push(set),
            None => groups.push((&v.scope, vec![set])),
        }
    }
    let effects: Vec<IrEffect> = groups
        .into_iter()
        .filter_map(|(scope, body)| {
            let every = pack
                .data()
                .scopes
                .iter()
                .find(|s| s.name == scope)?
                .every_effect
                .clone()?;
            let span = body.first().map(effect_span)?;
            Some(IrEffect::Iterate {
                effect_form: every,
                filter: None,
                body,
                span,
            })
        })
        .collect();
    if effects.is_empty() {
        return None;
    }
    let mut node = lower_effects_spanned(&effects, ctx);
    for key in startup.blocks.iter().rev() {
        node = vec![SNode::block(key.clone(), node, None)];
    }
    Some((startup.path, node))
}

fn effect_span(e: &IrEffect) -> Span {
    match e {
        IrEffect::Call { span, .. }
        | IrEffect::If { span, .. }
        | IrEffect::Scoped { span, .. }
        | IrEffect::Iterate { span, .. }
        | IrEffect::SetVar { span, .. }
        | IrEffect::VarOp { span, .. }
        | IrEffect::CallScripted { span, .. }
        | IrEffect::Raw { span, .. }
        | IrEffect::SetTemp { span, .. }
        | IrEffect::TempOp { span, .. } => *span,
    }
}

/// Calls the hook the declaration's construct schema names (its warnings go
/// to `warnings`). Returns the output and whether it replaces the checker's
/// localisation (`LoweringHook::replaces_loc`).
/// The build's context for the hooks, with the declarations of the build
/// by reference kind (`BuildContext::declared`).
fn build_with_declared(
    input: &CodegenInput,
    decls: &[&IrDecl],
    constructs: &ConstructRegistry,
    pack: &dyn GamePack,
) -> BuildContext {
    let mut declared: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for d in decls.iter().filter(|d| d.form.is_plain()) {
        if let Some(kind) = constructs
            .resolve_form(&[pack.id()], &d.construct, d.form)
            .and_then(|s| s.defines.as_ref())
        {
            declared
                .entry(kind.clone())
                .or_default()
                .insert(d.generated_id.clone());
        }
    }
    BuildContext {
        declared: Arc::new(declared),
        ..input.build.clone()
    }
}

/// The top-level declarations (both forms, as indices into `decls`) of
/// each hook that lowers any, in source order, hooks in order of their
/// first declaration.
fn by_hook<'p>(
    decls: &[&IrDecl],
    constructs: &ConstructRegistry,
    pack: &'p dyn GamePack,
) -> Vec<(&'p dyn LoweringHook, Vec<usize>)> {
    let mut by_name: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, d) in decls.iter().enumerate() {
        let Some(Lowering::Hook(name)) = constructs
            .resolve_form(&[pack.id()], &d.construct, d.form)
            .map(|s| &s.lowering)
        else {
            continue;
        };
        match by_name.iter_mut().find(|(n, _)| n == name) {
            Some((_, ds)) => ds.push(i),
            None => by_name.push((name.clone(), vec![i])),
        }
    }
    by_name
        .into_iter()
        .filter_map(|(name, ds)| Some((pack.hook(&name)?, ds)))
        .collect()
}

/// `LoweringHook::check_all` once per hook, with the top-level
/// declarations it lowers (both forms), in source order.
fn check_all(
    decls: &[&IrDecl],
    constructs: &ConstructRegistry,
    pack: &dyn GamePack,
    build: &BuildContext,
    diags: &mut Vec<Diagnostic>,
) {
    for (hook, indices) in by_hook(decls, constructs, pack) {
        let ds: Vec<&IrDecl> = indices.iter().map(|&i| decls[i]).collect();
        diags.extend(hook.check_all(&ds, build));
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_decl(
    decl: &IrDecl,
    loc: &[IrLoc],
    input: &CodegenInput,
    build: &BuildContext,
    constructs: &ConstructRegistry,
    pack: &dyn GamePack,
    plan: &FnPlan,
    warnings: &mut Vec<Diagnostic>,
) -> Result<(LoweringOutput, bool), Vec<Diagnostic>> {
    let fail = |msg: String| vec![Diagnostic::error("E1203", msg, decl.span)];
    let Some(schema) = constructs.resolve_form(&[pack.id()], &decl.construct, decl.form) else {
        return Err(fail(format!("unknown construct `{}`", decl.construct)));
    };
    let hook_name = match &schema.lowering {
        Lowering::Hook(name) => name,
        Lowering::Comptime(path) => {
            return Err(fail(format!(
                "construct `{}` is lowered by comptime fn `{path}`, but no lowered output was given",
                decl.construct
            )));
        }
    };
    let Some(hook) = pack.hook(hook_name) else {
        return Err(fail(format!(
            "game pack `{}` has no lowering hook `{hook_name}` (construct `{}`)",
            pack.id(),
            decl.construct
        )));
    };
    let hook_input = LoweringInput {
        decl: plan.inline_decl(decl),
        loc: loc.to_vec(),
        mod_id: input.mod_id.clone(),
        build: build.clone(),
    };
    let output = hook.lower(&hook_input)?;
    warnings.extend(hook.lint(&hook_input));
    Ok((output, hook.replaces_loc()))
}

fn add_output(
    files: &mut BTreeMap<String, FileAcc>,
    output: LoweringOutput,
    span: Span,
    pack: &dyn GamePack,
    loc: &mut LocAcc,
    diags: &mut Vec<Diagnostic>,
) {
    for OutputFile { path, nodes } in output.files {
        if !check_path(&path, span, diags) {
            continue;
        }
        let depth = pack.merge_depth(&path);
        let acc = files.entry(path).or_default();
        for node in nodes {
            // A file-level setting every lowering repeats (an event
            // namespace declaration) is written once per file.
            let scalar = !node.key.is_empty()
                && !matches!(node.value, PdxValue::Block(_) | PdxValue::Raw(_));
            if scalar {
                if acc.scalars.contains(&node) {
                    continue;
                }
                acc.scalars.push(node.clone());
            }
            acc.push_merged(node, span, depth);
        }
    }
    loc.extend(&output.loc, diags);
}

/// Output paths must stay inside the mod folder: relative, `/`-separated,
/// no empty, `.` or `..` segments, no drive letters.
fn check_path(path: &str, span: Span, diags: &mut Vec<Diagnostic>) -> bool {
    let ok = !path.is_empty()
        && !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..");
    if !ok {
        diags.push(
            Diagnostic::error("E1204", format!("invalid output path `{path}`"), span)
                .with_help("output paths are relative to the mod folder and use `/`"),
        );
    }
    ok
}

/// One output file being built.
#[derive(Default)]
struct FileAcc {
    nodes: Vec<PdxNode>,
    /// `(1-based line, span)`.
    map: Vec<(usize, Span)>,
    next_line: usize,
    /// Set for localisation files (written with `write_loc` instead).
    loc: Option<LocFile>,
    /// Top-level `key = value` nodes of lowerings written so far.
    scalars: Vec<PdxNode>,
}

impl FileAcc {
    fn line(&self) -> usize {
        self.next_line.max(1)
    }

    fn push_plain(&mut self, node: PdxNode, span: Option<Span>) {
        let line = self.line();
        if let Some(span) = span {
            self.map.push((line, span));
        }
        self.next_line = line + line_count(&node);
        self.nodes.push(node);
    }

    /// Pushes `node`, or merges it into the last top-level block with the
    /// same key when `depth > 0` (see `GamePack::merge_depth`). Map lines of
    /// everything after an insertion move down with it.
    fn push_merged(&mut self, node: PdxNode, span: Span, depth: usize) {
        let target = (depth > 0 && matches!(node.value, PdxValue::Block(_)))
            .then(|| {
                self.nodes
                    .iter()
                    .rposition(|n| n.key == node.key && matches!(n.value, PdxValue::Block(_)))
            })
            .flatten();
        let Some(i) = target else {
            self.push_plain(node, Some(span));
            return;
        };
        let start = 1 + self.nodes[..i].iter().map(line_count).sum::<usize>();
        let PdxValue::Block(children) = node.value else {
            unreachable!("checked above")
        };
        let added = merge_into(
            &mut self.nodes[i],
            children,
            depth,
            start,
            span,
            &mut self.map,
        );
        self.next_line = self.line() + added;
    }

    fn push_spanned(&mut self, node: &SNode) {
        let line = self.line();
        let node = node.finish(line, &mut self.map);
        self.next_line = line + line_count(&node);
        self.nodes.push(node);
    }
}

/// Appends `children` to the block `into` (which starts on line `start`),
/// merging child blocks with a key already there while `depth > 1`.
/// Records `span` at each inserted node's line and moves later map lines
/// down. Returns the number of lines added.
fn merge_into(
    into: &mut PdxNode,
    children: Vec<PdxNode>,
    depth: usize,
    start: usize,
    span: Span,
    map: &mut Vec<(usize, Span)>,
) -> usize {
    let mut added = 0;
    for child in children {
        let total = line_count(into);
        let PdxValue::Block(kids) = &mut into.value else {
            unreachable!("merge target is a block")
        };
        let existing = (depth > 1 && matches!(child.value, PdxValue::Block(_)))
            .then(|| {
                kids.iter()
                    .rposition(|k| k.key == child.key && matches!(k.value, PdxValue::Block(_)))
            })
            .flatten();
        if let Some(j) = existing {
            let child_start = start + 1 + kids[..j].iter().map(line_count).sum::<usize>();
            let PdxValue::Block(grand) = child.value else {
                unreachable!("checked above")
            };
            added += merge_into(&mut kids[j], grand, depth - 1, child_start, span, map);
            continue;
        }
        // An empty block is one line (`key = { }`); it opens up around the child.
        let (line, lines) = if kids.is_empty() {
            (start + 1, line_count(&child) + 1)
        } else {
            (start + total - 1, line_count(&child))
        };
        for (l, _) in map.iter_mut() {
            if *l >= line {
                *l += lines;
            }
        }
        map.push((line, span));
        kids.push(child);
        added += lines;
    }
    added
}

#[derive(Default)]
struct LocAcc {
    entries: Vec<IrLoc>,
    by_key: HashMap<String, usize>,
}

impl LocAcc {
    fn extend(&mut self, entries: &[IrLoc], diags: &mut Vec<Diagnostic>) {
        for e in entries {
            match self.by_key.get(&e.key) {
                Some(&i) if self.entries[i].text == e.text => {}
                Some(&i) => diags.push(
                    Diagnostic::error(
                        "E1205",
                        format!("localisation key `{}` has two different texts", e.key),
                        e.span,
                    )
                    .with_label(self.entries[i].span, "first text here"),
                ),
                None => {
                    self.by_key.insert(e.key.clone(), self.entries.len());
                    self.entries.push(e.clone());
                }
            }
        }
    }
}
