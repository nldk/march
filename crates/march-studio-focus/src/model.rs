//! The tree as the canvas shows it: the checked `IrDecl` of the tree plus
//! the pack's preview of it. Positions always come from
//! [`GamePack::preview`], i.e. the same layout code that writes the game
//! files; the canvas never places a focus itself.

use march_codegen::Item;
use march_diagnostics::{FileId, Severity, Span};
use march_edit::{DeclInfo, DeclPath};
use march_gamepack::GamePack;
use march_ir::construct::ClauseKind;
use march_ir::ir::{IrDecl, IrLoc};
use march_preview::EdgeKind;
use march_sema::CheckOutput;
use march_sema::Type;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// One focus box.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusBox {
    /// Generated ID (stable across rebuilds; selection uses it).
    pub id: String,
    /// MARCH name, as written in references.
    pub name: String,
    pub label: String,
    /// Sprite name (`GFX_…`).
    pub icon: Option<String>,
    pub days: i64,
    /// Game grid position (the written `x`/`y`).
    pub x: i32,
    pub y: i32,
    /// The declaration to edit; `None` for generated focuses.
    pub decl: Option<DeclPath>,
    /// Produced by comptime code, a class or a library: shown, not edited.
    pub read_only: bool,
    /// Where it is declared (for "go to source").
    pub source: Option<PathBuf>,
    /// Index into the tree's `IrDecl::children`.
    pub child: usize,
    /// First error (else warning) the checker reported inside it.
    pub problem: Option<(Severity, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub kind: EdgeKind,
    /// A prerequisite in an OR group with others (drawn dashed).
    pub alternative: bool,
}

/// What the construct schemas say about the tree's children.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TreeSchema {
    pub child_keyword: String,
    /// The `refs` clause of the child kind (prerequisites).
    pub prereq_clause: Option<String>,
    /// The `refs any` clause of the child kind (mutual exclusion).
    pub exclusive_clause: Option<String>,
    /// Required `String` fields (filled with the name for a new focus).
    pub required_text_fields: Vec<String>,
}

#[derive(Debug, Clone)]
struct Known {
    name: String,
    decl: Option<DeclPath>,
    read_only: bool,
}

#[derive(Debug, Clone)]
pub struct TreeModel {
    pub tree: DeclPath,
    pub ir: IrDecl,
    pub loc: Vec<IrLoc>,
    pub schema: TreeSchema,
    pub nodes: Vec<FocusBox>,
    pub edges: Vec<Edge>,
    /// Layout errors of the latest relayout (the nodes are then the last
    /// good ones).
    pub errors: Vec<String>,
    known: HashMap<String, Known>,
    files: BTreeMap<FileId, PathBuf>,
    /// The checker's first problem inside each focus, by generated ID.
    problems: HashMap<String, (Severity, String)>,
    /// Display labels from the first layout (with localisation); later
    /// relayouts skip the localisation lookups.
    labels: HashMap<String, String>,
    index: HashMap<String, usize>,
}

/// The MARCH name of a generated ID without other information
/// (`mod__Name` → `Name`).
pub fn name_of_id(id: &str) -> &str {
    id.rsplit_once("__").map_or(id, |(_, n)| n)
}

impl TreeModel {
    /// The model of `tree` from a check. `decls` are the workspace's
    /// declarations: focuses without an editable one are read-only.
    pub fn build(
        tree: &DeclPath,
        out: &CheckOutput,
        decls: &[DeclInfo],
        pack: &dyn GamePack,
    ) -> Result<TreeModel, String> {
        let (keyword, name) = tree
            .segments
            .last()
            .ok_or_else(|| "not a declaration".to_string())?;
        let files: BTreeMap<FileId, PathBuf> = out
            .files
            .iter()
            .map(|(id, p)| (*id, PathBuf::from(p)))
            .collect();
        let wanted_id = decls
            .iter()
            .find(|d| d.path == *tree)
            .and_then(|d| d.generated_id.clone());
        let (ir, loc) = out
            .items
            .iter()
            .find_map(|item| match item {
                Item::Decl { decl, loc } if decl.construct == *keyword => {
                    let hit = match &wanted_id {
                        Some(id) => decl.generated_id == *id,
                        None => {
                            name_of_id(&decl.generated_id) == name
                                && files.get(&decl.span.file).map(PathBuf::as_path)
                                    == Some(tree.file.as_path())
                        }
                    };
                    hit.then(|| (decl.clone(), loc.clone()))
                }
                _ => None,
            })
            .ok_or_else(|| format!("`{name}` is not in the latest check"))?;

        let schema = tree_schema(out, keyword);
        let mut known = HashMap::new();
        for d in decls {
            if let Some(id) = &d.generated_id {
                let editable = !d.read_only && d.path.segments.starts_with(&tree.segments);
                known.insert(
                    id.clone(),
                    Known {
                        name: d.name.clone(),
                        decl: editable.then(|| d.path.clone()),
                        read_only: !editable,
                    },
                );
            }
        }
        let problems = problems_by_child(&ir, out);
        let mut model = TreeModel {
            tree: tree.clone(),
            ir,
            loc,
            schema,
            nodes: Vec::new(),
            edges: Vec::new(),
            errors: Vec::new(),
            known,
            files,
            problems,
            labels: HashMap::new(),
            index: HashMap::new(),
        };
        model.relayout(pack);
        Ok(model)
    }

    /// Lays the (possibly locally edited) `ir` out again with the pack. On
    /// layout errors the previous nodes stay and `errors` says why.
    pub fn relayout(&mut self, pack: &dyn GamePack) -> bool {
        let loc: &[IrLoc] = if self.labels.is_empty() {
            &self.loc
        } else {
            &[]
        };
        let preview = match pack.preview(&self.ir, loc) {
            None => {
                self.errors = vec![format!("the game pack cannot draw `{}`", self.ir.construct)];
                return false;
            }
            Some(Err(diags)) => {
                self.errors = diags.into_iter().map(|d| d.message).collect();
                return false;
            }
            Some(Ok(p)) => p,
        };
        self.errors.clear();
        let mut nodes = Vec::with_capacity(preview.nodes.len());
        let mut index = HashMap::with_capacity(preview.nodes.len());
        let children: HashMap<&str, usize> = self
            .ir
            .children
            .iter()
            .enumerate()
            .map(|(i, c)| (c.generated_id.as_str(), i))
            .collect();
        for n in &preview.nodes {
            let Some(&child) = children.get(n.id.as_str()) else {
                continue;
            };
            let span = self.ir.children[child].span;
            let known = self.known.get(&n.id);
            let name = known
                .map(|k| k.name.clone())
                .unwrap_or_else(|| name_of_id(&n.id).to_string());
            let label = self
                .labels
                .entry(n.id.clone())
                .or_insert_with(|| {
                    if n.label == n.id {
                        name.clone()
                    } else {
                        n.label.clone()
                    }
                })
                .clone();
            let problem = self.problems.get(&n.id).cloned();
            index.insert(n.id.clone(), nodes.len());
            nodes.push(FocusBox {
                id: n.id.clone(),
                name,
                label,
                icon: n.icon.clone(),
                days: n.cost_days,
                x: n.x,
                y: n.y,
                decl: known.and_then(|k| k.decl.clone()),
                read_only: known.is_none_or(|k| k.read_only),
                source: self.files.get(&span.file).cloned(),
                child,
                problem,
            });
        }
        let group = |k: EdgeKind| match k {
            EdgeKind::Prerequisite { group } => group,
            EdgeKind::Exclusive => usize::MAX,
        };
        let mut groups: HashMap<(&str, usize), usize> = HashMap::new();
        for e in &preview.edges {
            *groups.entry((e.to.as_str(), group(e.kind))).or_default() += 1;
        }
        self.edges = preview
            .edges
            .iter()
            .filter_map(|e| {
                Some(Edge {
                    from: *index.get(&e.from)?,
                    to: *index.get(&e.to)?,
                    kind: e.kind,
                    alternative: matches!(e.kind, EdgeKind::Prerequisite { .. })
                        && groups[&(e.to.as_str(), group(e.kind))] > 1,
                })
            })
            .collect();
        self.nodes = nodes;
        self.index = index;
        true
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    /// The name to write for a generated ID in a reference.
    pub fn ref_name(&self, id: &str) -> String {
        self.known
            .get(id)
            .map(|k| k.name.clone())
            .unwrap_or_else(|| name_of_id(id).to_string())
    }

    /// Registers a focus added by the editor before the next check knows it.
    pub(crate) fn remember(&mut self, id: &str, name: &str, decl: DeclPath) {
        self.known.insert(
            id.to_owned(),
            Known {
                name: name.to_owned(),
                decl: Some(decl),
                read_only: false,
            },
        );
    }

    /// The file the tree is declared in.
    pub fn file(&self) -> &Path {
        &self.tree.file
    }

    /// Positions of every focus when the hints of `moving` are cleared: the
    /// base an `@layout(dx:, dy:)` is relative to.
    pub fn base_positions(
        &self,
        pack: &dyn GamePack,
        moving: &[usize],
    ) -> Result<HashMap<String, (i32, i32)>, String> {
        let mut ir = self.ir.clone();
        for &i in moving {
            ir.children[self.nodes[i].child].layout = None;
        }
        match pack.preview(&ir, &self.loc) {
            Some(Ok(p)) => Ok(p.nodes.into_iter().map(|n| (n.id, (n.x, n.y))).collect()),
            Some(Err(d)) => Err(d
                .into_iter()
                .map(|d| d.message)
                .collect::<Vec<_>>()
                .join("; ")),
            None => Err("the game pack cannot lay this tree out".into()),
        }
    }

    /// The prefix of generated IDs in this tree (`mod__`).
    pub(crate) fn id_prefix(&self) -> String {
        match self.ir.generated_id.rsplit_once("__") {
            Some((m, _)) => format!("{m}__"),
            None => String::new(),
        }
    }
}

fn tree_schema(out: &CheckOutput, keyword: &str) -> TreeSchema {
    let schema = |kw: &str| out.constructs.iter().find(|s| s.keyword == kw);
    let Some(child_kw) = schema(keyword).and_then(|s| s.children.first()) else {
        return TreeSchema::default();
    };
    let mut ts = TreeSchema {
        child_keyword: child_kw.keyword.clone(),
        ..TreeSchema::default()
    };
    if let Some(child) = schema(&child_kw.keyword) {
        let defines = child.defines.clone().unwrap_or_default();
        for c in &child.clauses {
            match &c.kind {
                ClauseKind::Refs(k) if *k == defines && ts.prereq_clause.is_none() => {
                    ts.prereq_clause = Some(c.name.clone())
                }
                ClauseKind::RefsAny(k) if *k == defines && ts.exclusive_clause.is_none() => {
                    ts.exclusive_clause = Some(c.name.clone())
                }
                _ => {}
            }
        }
        ts.required_text_fields = child
            .fields
            .iter()
            .filter(|f| f.default.is_none() && matches!(f.ty, Type::String))
            .map(|f| f.name.clone())
            .collect();
    }
    ts
}

/// The first error (else warning) the checker reported inside each child.
fn problems_by_child(tree: &IrDecl, out: &CheckOutput) -> HashMap<String, (Severity, String)> {
    let mut found: HashMap<String, (Severity, String)> = HashMap::new();
    for d in out
        .diagnostics
        .iter()
        .filter(|d| d.severity != Severity::Note)
    {
        let s: Span = d.primary.span;
        if s.file != tree.span.file || s.start < tree.span.start || s.end > tree.span.end {
            continue;
        }
        for c in &tree.children {
            let cs = c.span;
            if cs.file == s.file && s.start >= cs.start && s.end <= cs.end {
                let better = found.get(&c.generated_id).is_none_or(|(sev, _)| {
                    *sev != Severity::Error && d.severity == Severity::Error
                });
                if better {
                    found.insert(c.generated_id.clone(), (d.severity, d.message.clone()));
                }
            }
        }
    }
    found
}
