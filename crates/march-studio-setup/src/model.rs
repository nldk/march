//! One `setup <TAG> { … }` declaration read from its document's current
//! text: a small tree of entries (`key = value`, `key += [a, b]`) and
//! groups (`politics { … }`, `at 1939.1.1 { … }`, `withDlc "X" { … }`)
//! with their exact byte ranges, so edits can touch only what changes.
//! Read fresh every frame, so it never goes stale after an edit, undo or
//! reload. Field names live in [`crate::fields`].

use crate::fields::{self, AT, Field, WITH_DLC, WITHOUT_DLC};
use march_diagnostics::{FileId, Severity};
use march_edit::DeclPath;
use march_gamepack::start::Date;
use march_syntax::ast::{
    AssignOp, BodyEntry, BodyEntryKind, DeclName, Expr, ExprKind, GenericDecl, ItemKind, Stmt,
    StmtKind,
};
use std::ops::Range;

/// How an entry changes the game's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// `=`: replaces it.
    Set,
    /// `+=`: adds to a list (or a number).
    Add,
    /// `-=`: removes from a list.
    Sub,
}

/// One item of a list value (`game.tech_support` in `[game.tech_support]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub text: String,
    pub range: Range<usize>,
}

impl Item {
    /// The object it names (`game.X` → `X`).
    pub fn id(&self) -> &str {
        fields::item_id(&self.text)
    }
}

/// `key op value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub op: Op,
    /// The value's source text.
    pub value: String,
    pub value_range: Range<usize>,
    /// The whole entry.
    pub range: Range<usize>,
    /// The items when the value is a list literal.
    pub items: Option<Vec<Item>>,
}

/// `name [arg] { … }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    /// The date of `at`, the DLC of `withDlc` (unquoted).
    pub arg: Option<String>,
    pub body: Body,
    pub range: Range<usize>,
    /// Just after `{`.
    pub open: usize,
    /// At `}`.
    pub close: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Body {
    pub entries: Vec<Entry>,
    pub groups: Vec<Group>,
    /// Anything else (effects, raw blocks…), kept as written.
    pub other: Vec<Range<usize>>,
}

impl Body {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.groups.is_empty() && self.other.is_empty()
    }

    /// How many things the body holds.
    pub fn len(&self) -> usize {
        self.entries.len() + self.groups.len() + self.other.len()
    }

    /// The first plain group `name { … }` (no argument).
    pub fn group(&self, name: &str) -> Option<&Group> {
        self.groups
            .iter()
            .find(|g| g.name == name && g.arg.is_none())
    }

    /// The body of the groups along `path` (empty path: this body).
    pub fn body_at(&self, path: &[&str]) -> Option<&Body> {
        match path.split_first() {
            None => Some(self),
            Some((first, rest)) => self.group(first)?.body.body_at(rest),
        }
    }

    /// The group at `path` (non-empty).
    pub fn group_at(&self, path: &[&str]) -> Option<&Group> {
        let (last, parents) = path.split_last()?;
        self.body_at(parents)?.group(last)
    }

    /// The entries of `path` (blocks, then the key), in order.
    pub fn entries_at(&self, path: &[&str]) -> Vec<&Entry> {
        let Some((key, parents)) = path.split_last() else {
            return Vec::new();
        };
        self.body_at(parents)
            .map(|b| b.entries.iter().filter(|e| e.key == *key).collect())
            .unwrap_or_default()
    }

    /// The last `key = value` of a field.
    pub fn scalar(&self, field: Field) -> Option<&Entry> {
        self.entries_at(field.path())
            .into_iter()
            .rfind(|e| e.op == Op::Set)
    }

    /// The entries of a map field's block (`popularity { … }`).
    pub fn map(&self, field: Field) -> Vec<&Entry> {
        self.body_at(field.path())
            .map(|b| b.entries.iter().collect())
            .unwrap_or_default()
    }
}

/// Which players and dates a part of the setup applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer<'a> {
    /// `None`: the game's start (the setup's top level).
    pub date: Option<Date>,
    /// `Some((dlc, true))`: `withDlc`, `(dlc, false)`: `withoutDlc`.
    pub dlc: Option<(String, bool)>,
    pub body: &'a Body,
    /// The `at` / `withDlc` group, if any.
    pub group: Option<&'a Group>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The file has syntax errors: edits are refused until it is fixed.
    Broken(String),
}

/// One `setup <TAG>` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupModel {
    pub path: DeclPath,
    /// The country (`BEL`).
    pub tag: String,
    /// `false`: the project has no such declaration yet (the first edit
    /// creates it).
    pub exists: bool,
    pub body: Body,
    pub range: Range<usize>,
    pub open: usize,
    pub close: usize,
}

fn r(span: march_diagnostics::Span) -> Range<usize> {
    span.start as usize..span.end as usize
}

/// The `{` after byte `from`, and the `}` ending at `end`.
fn braces(text: &str, from: usize, end: usize) -> Option<(usize, usize)> {
    let open = from + text.get(from..end)?.find('{')? + 1;
    let close = text.get(..end)?.rfind('}')?;
    (close >= open).then_some((open, close))
}

fn entry(text: &str, key: &str, op: AssignOp, value: &Expr, range: Range<usize>) -> Option<Entry> {
    let op = match op {
        AssignOp::Assign => Op::Set,
        AssignOp::AddAssign => Op::Add,
        AssignOp::SubAssign => Op::Sub,
        _ => return None,
    };
    let vr = r(value.span);
    let items = match &value.kind {
        ExprKind::List(items) => Some(
            items
                .iter()
                .map(|e| Item {
                    text: text[r(e.span)].to_owned(),
                    range: r(e.span),
                })
                .collect(),
        ),
        _ => None,
    };
    Some(Entry {
        key: key.to_owned(),
        op,
        value: text.get(vr.clone())?.to_owned(),
        value_range: vr,
        range,
        items,
    })
}

fn single_key(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Path(p) if p.len() == 1 => Some(&p[0].text),
        _ => None,
    }
}

fn decl_group(text: &str, d: &GenericDecl) -> Option<Group> {
    let range = r(d.span);
    let after = d.name.as_ref().map_or(d.keyword.span.end, |n| n.span().end) as usize;
    let (open, close) = braces(text, after, range.end)?;
    // `at 1939.1.1` (a date literal), `withDlc "X"`, `name`.
    let arg = d.name.as_ref().map(|n| match n {
        DeclName::Ident(i) => i.text.clone(),
        DeclName::Str(s) => text[r(s.span)].trim_matches('"').to_owned(),
        DeclName::Object(e) => text[r(e.span)].trim().to_owned(),
    });
    let mut body = Body::default();
    for e in d.body.as_deref().unwrap_or_default() {
        body_entry(text, e, &mut body);
    }
    Some(Group {
        name: d.keyword.text.clone(),
        arg,
        body,
        range,
        open,
        close,
    })
}

fn body_entry(text: &str, e: &BodyEntry, out: &mut Body) {
    let range = r(e.span);
    match &e.kind {
        BodyEntryKind::Field { key, value } => {
            if let Some(en) = entry(text, &key.text, AssignOp::Assign, value, range.clone()) {
                return out.entries.push(en);
            }
        }
        BodyEntryKind::Block { name, stmts } => {
            if let Some((open, close)) = braces(text, name.span.end as usize, range.end) {
                let mut body = Body::default();
                for s in stmts {
                    stmt(text, s, &mut body);
                }
                return out.groups.push(Group {
                    name: name.text.clone(),
                    arg: None,
                    body,
                    range,
                    open,
                    close,
                });
            }
        }
        BodyEntryKind::Nested(d) => {
            if let Some(g) = decl_group(text, d) {
                return out.groups.push(g);
            }
        }
        BodyEntryKind::Stmt(s) => return stmt(text, s, out),
        _ => {}
    }
    out.other.push(range);
}

fn stmt(text: &str, s: &Stmt, out: &mut Body) {
    let range = r(s.span);
    match &s.kind {
        StmtKind::Assign { target, op, value } => {
            if let Some(key) = single_key(target)
                && let Some(en) = entry(text, key, *op, value, range.clone())
            {
                return out.entries.push(en);
            }
        }
        StmtKind::Decl(d) => {
            if let Some(g) = decl_group(text, d) {
                return out.groups.push(g);
            }
        }
        _ => {}
    }
    out.other.push(range);
}

impl SetupModel {
    /// The setup at `path` (`[("setup", "BEL")]`) in `text`. A missing
    /// declaration reads as an empty, not yet existing setup.
    pub fn read(text: &str, path: &DeclPath) -> Result<SetupModel, ReadError> {
        let tag = path
            .segments
            .first()
            .map(|s| s.1.clone())
            .unwrap_or_default();
        let (file, diags) = march_syntax::parse(FileId(0), text);
        if let Some(d) = diags.iter().find(|d| d.severity == Severity::Error) {
            return Err(ReadError::Broken(d.message.clone()));
        }
        let keyword = path
            .segments
            .first()
            .map_or(fields::KEYWORD, |s| s.0.as_str());
        for item in &file.items {
            let ItemKind::Declaration(d) = &item.kind else {
                continue;
            };
            let name = match &d.name {
                Some(DeclName::Ident(i)) => i.text.as_str(),
                _ => continue,
            };
            if d.keyword.text != keyword || name != tag {
                continue;
            }
            let range = r(item.span);
            let Some(g) = decl_group(text, d) else {
                return Err(ReadError::Broken(format!("`{keyword} {tag}` has no body")));
            };
            return Ok(SetupModel {
                path: path.clone(),
                tag,
                exists: true,
                body: g.body,
                range,
                open: g.open,
                close: g.close,
            });
        }
        Ok(SetupModel {
            path: path.clone(),
            tag,
            exists: false,
            body: Body::default(),
            range: text.len()..text.len(),
            open: text.len(),
            close: text.len(),
        })
    }

    /// The `at` group for `date`, if written.
    pub fn at_group(&self, date: Date) -> Option<&Group> {
        self.body
            .groups
            .iter()
            .find(|g| g.name == AT && g.arg.as_deref().and_then(fields::parse_date) == Some(date))
    }

    /// Every part of the setup with when and for whom it applies, in the
    /// order they apply: the top level, its DLC groups, then each `at`
    /// group by date (with its DLC groups).
    pub fn layers(&self) -> Vec<Layer<'_>> {
        fn push<'a>(
            out: &mut Vec<Layer<'a>>,
            date: Option<Date>,
            body: &'a Body,
            g: Option<&'a Group>,
        ) {
            out.push(Layer {
                date,
                dlc: None,
                body,
                group: g,
            });
            for g in &body.groups {
                let with = match g.name.as_str() {
                    WITH_DLC => true,
                    WITHOUT_DLC => false,
                    _ => continue,
                };
                if let Some(dlc) = &g.arg {
                    out.push(Layer {
                        date,
                        dlc: Some((dlc.clone(), with)),
                        body: &g.body,
                        group: Some(g),
                    });
                }
            }
        }
        let mut out = Vec::new();
        push(&mut out, None, &self.body, None);
        let mut ats: Vec<(Date, &Group)> = self
            .body
            .groups
            .iter()
            .filter(|g| g.name == AT)
            .filter_map(|g| Some((fields::parse_date(g.arg.as_deref()?)?, g)))
            .collect();
        ats.sort_by_key(|(d, _)| *d);
        for (d, g) in ats {
            push(&mut out, Some(d), &g.body, Some(g));
        }
        out
    }

    /// Everything in the setup the editor has no field for (shown as code).
    pub fn other_ranges(&self) -> Vec<Range<usize>> {
        let known: Vec<&str> = Field::ALL.iter().map(|f| f.path()[0]).collect();
        let mut out = self.body.other.clone();
        for e in &self.body.entries {
            if !known.contains(&e.key.as_str()) {
                out.push(e.range.clone());
            }
        }
        for g in &self.body.groups {
            let structural = [AT, WITH_DLC, WITHOUT_DLC, fields::ARMY];
            if !known.contains(&g.name.as_str()) && !structural.contains(&g.name.as_str()) {
                out.push(g.range.clone());
            }
        }
        out.sort_by_key(|r| r.start);
        out
    }
}
