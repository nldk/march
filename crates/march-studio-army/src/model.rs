//! The army of one country setup, read from its document's current text
//! every frame (so it never goes stale after an edit, undo or reload): the
//! data ([`ArmyStart`]) plus where each entry and field is in the source,
//! for [`crate::ops`] to write the smallest edit.

use crate::syntax as kw;
use march_diagnostics::FileId;
use march_edit::DeclPath;
use march_gamepack::start::{
    AirWingStart, ArmyStart, DivisionStart, ProductionStart, TemplateStart,
};
use march_syntax::ast::{
    BodyEntry, BodyEntryKind, DeclName, Expr, ExprKind, GenericDecl, ItemKind, RawBlock, Stmt,
    StmtKind, StrPart,
};
use std::collections::BTreeMap;
use std::ops::Range;

/// Why there is no model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// No such setup in the file.
    NotFound,
}

/// One entry of the army block (a template, division, air wing or
/// production line) and where its parts are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Entry {
    /// The whole entry.
    pub span: Range<usize>,
    /// The offset of its closing `}` (`None`: no body).
    pub close: Option<usize>,
    /// The offset just after its opening `{`.
    pub open: Option<usize>,
    /// The name (`"1e Infanterie"`, `Infanterie`), as written.
    pub name: Option<Range<usize>>,
    /// Field name → (whole `key = value` span, value span).
    pub fields: BTreeMap<String, (Range<usize>, Range<usize>)>,
    /// The body is on one line with the braces.
    pub one_line: bool,
}

impl Entry {
    pub fn value(&self, field: &str) -> Option<Range<usize>> {
        self.fields.get(field).map(|(_, v)| v.clone())
    }
}

/// The setup declaration the army belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupInfo {
    /// The setup's name (`BEL`).
    pub name: String,
    pub span: Range<usize>,
    /// The offset of the setup's closing `}`.
    pub close: usize,
    /// Indentation of the setup's own line.
    pub indent: String,
}

/// The `army { … }` block.
#[derive(Debug, Clone, PartialEq)]
pub struct ArmyBlock {
    pub span: Range<usize>,
    /// The offset of the army's closing `}`.
    pub close: usize,
    /// Indentation of the entries inside.
    pub indent: String,
    pub data: ArmyStart,
    /// One per `data.templates`, same order.
    pub templates: Vec<Entry>,
    pub divisions: Vec<Entry>,
    pub air_wings: Vec<Entry>,
    pub production: Vec<Entry>,
    /// One per `data.templates`: the template's name in the game (its
    /// `name`, else its key).
    pub template_names: Vec<String>,
    /// Anything else inside (`paradox { … }` kept from the game, …):
    /// shown read-only.
    pub others: Vec<Range<usize>>,
}

impl ArmyBlock {
    /// Template `idx`'s name in the game.
    pub fn game_name(&self, idx: usize) -> &str {
        self.template_names
            .get(idx)
            .map(String::as_str)
            .or_else(|| self.data.templates.get(idx).map(|t| t.name.as_str()))
            .unwrap_or_default()
    }

    pub fn template(&self, name: &str) -> Option<(usize, &TemplateStart)> {
        self.data
            .templates
            .iter()
            .enumerate()
            .find(|(_, t)| t.name == name)
    }

    /// How many divisions use template `name`.
    pub fn uses(&self, name: &str) -> usize {
        self.data
            .divisions
            .iter()
            .filter(|d| d.template == name)
            .count()
    }

    /// Division indices by province, provinces sorted.
    pub fn by_province(&self) -> BTreeMap<u32, Vec<usize>> {
        let mut out: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (i, d) in self.data.divisions.iter().enumerate() {
            out.entry(d.province).or_default().push(i);
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArmyModel {
    pub path: DeclPath,
    pub setup: SetupInfo,
    /// `None`: the setup has no `army` (the game's army is kept).
    pub army: Option<ArmyBlock>,
    /// `false`: the setup is not written yet (the setup editor writes it on
    /// the first change); "Edit the army" writes it with its army.
    pub written: bool,
    /// The armies inside `withDlc "X" { … }` sections (nested sections:
    /// every DLC of the chain), for players with those DLC. Edited in code.
    pub dlc_armies: Vec<Vec<String>>,
}

impl ArmyModel {
    /// The army of `path`'s setup, or — when `text` has no such setup and
    /// `path` names one (`setup TAG`) — an empty one not written yet.
    pub fn read_or_new(text: &str, path: &DeclPath) -> Result<ArmyModel, ReadError> {
        match ArmyModel::read(text, path) {
            Err(ReadError::NotFound) => ArmyModel::absent(text, path),
            other => other,
        }
    }

    /// The setup `path` names (`[("setup", "BEL")]`), not written in `text`.
    pub fn absent(text: &str, path: &DeclPath) -> Result<ArmyModel, ReadError> {
        let [(keyword, name)] = path.segments.as_slice() else {
            return Err(ReadError::NotFound);
        };
        if keyword != kw::SETUP || name.is_empty() {
            return Err(ReadError::NotFound);
        }
        Ok(ArmyModel {
            path: path.clone(),
            setup: SetupInfo {
                name: name.clone(),
                span: text.len()..text.len(),
                close: text.len(),
                indent: String::new(),
            },
            army: None,
            written: false,
            dlc_armies: Vec::new(),
        })
    }

    /// The army of the setup at `path` in `text`. Parse errors elsewhere
    /// are tolerated (the parser recovers).
    pub fn read(text: &str, path: &DeclPath) -> Result<ArmyModel, ReadError> {
        let (file, _) = march_syntax::parse(FileId(0), text);
        let mut decls: Vec<&GenericDecl> = file
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                ItemKind::Declaration(d) => Some(d),
                _ => None,
            })
            .collect();
        let mut found = None;
        for (depth, (keyword, name)) in path.segments.iter().enumerate() {
            let d = decls
                .iter()
                .copied()
                .find(|d| d.keyword.text == *keyword && decl_name(text, d) == *name)
                .ok_or(ReadError::NotFound)?;
            if depth + 1 == path.segments.len() {
                found = Some(d);
                break;
            }
            decls = d
                .body
                .iter()
                .flatten()
                .filter_map(|e| match &e.kind {
                    BodyEntryKind::Nested(n) => Some(n),
                    _ => None,
                })
                .collect();
        }
        let setup = found.ok_or(ReadError::NotFound)?;
        let span = range(setup.span);
        let close = closing_brace(text, &span).ok_or(ReadError::NotFound)?;
        let info = SetupInfo {
            name: decl_name(text, setup),
            close,
            indent: line_indent(text, span.start),
            span,
        };
        let army = setup
            .body
            .iter()
            .flatten()
            .find_map(|e| army_block(text, e));
        let mut dlc_armies = Vec::new();
        dlc_sections(text, setup, &mut Vec::new(), &mut dlc_armies);
        Ok(ArmyModel {
            path: path.clone(),
            setup: info,
            army,
            written: true,
            dlc_armies,
        })
    }
}

/// The DLC chains of `withDlc` sections below `d` that hold an army.
fn dlc_sections(text: &str, d: &GenericDecl, chain: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    for e in d.body.iter().flatten() {
        let BodyEntryKind::Nested(n) = &e.kind else {
            continue;
        };
        if n.keyword.text != kw::WITH_DLC {
            continue;
        }
        chain.push(decl_name(text, n));
        if n.body
            .iter()
            .flatten()
            .any(|e| matches!(&e.kind, BodyEntryKind::Block { name, .. } if name.text == kw::ARMY))
        {
            out.push(chain.clone());
        }
        dlc_sections(text, n, chain, out);
        chain.pop();
    }
}

/// A declaration's name as `DeclPath` segments write it: the identifier,
/// the string's text, the `for` target, else `""`.
pub fn decl_name(text: &str, d: &GenericDecl) -> String {
    match &d.name {
        Some(DeclName::Ident(i)) => i.text.clone(),
        Some(DeclName::Str(s)) => str_text(text, s),
        // `setup State(6)`: the value as written.
        Some(DeclName::Object(e)) => slice(text, e.span.start, e.span.end).to_owned(),
        None => d
            .for_clause
            .as_ref()
            .and_then(|f| {
                f.target
                    .as_ref()
                    .map(|t| slice(text, t.span.start, t.span.end).to_owned())
                    .or_else(|| {
                        let p: Vec<&str> = f.path.iter().map(|i| i.text.as_str()).collect();
                        (!p.is_empty()).then(|| p.join("."))
                    })
            })
            .unwrap_or_default(),
    }
}

fn str_text(text: &str, s: &march_syntax::ast::StrLit) -> String {
    let mut out = String::new();
    for p in &s.parts {
        match p {
            StrPart::Text(t) => out.push_str(t),
            StrPart::Interp(_) => {
                return slice(text, s.span.start + 1, s.span.end.saturating_sub(1)).to_owned();
            }
        }
    }
    out
}

fn slice(text: &str, start: u32, end: u32) -> &str {
    text.get(start as usize..end as usize).unwrap_or_default()
}

fn range(s: march_diagnostics::Span) -> Range<usize> {
    s.start as usize..s.end as usize
}

/// The offset of the `}` that ends `span` (the last one in it).
fn closing_brace(text: &str, span: &Range<usize>) -> Option<usize> {
    text.get(span.clone())?.rfind('}').map(|i| span.start + i)
}

/// The offset just after the first `{` in `span`.
fn opening_brace(text: &str, span: &Range<usize>) -> Option<usize> {
    text.get(span.clone())?
        .find('{')
        .map(|i| span.start + i + 1)
}

/// The leading whitespace of the line holding `at`.
pub fn line_indent(text: &str, at: usize) -> String {
    let start = text[..at.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    text[start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn army_block(text: &str, e: &BodyEntry) -> Option<ArmyBlock> {
    let (stmts, span): (Vec<&Stmt>, Range<usize>) = match &e.kind {
        BodyEntryKind::Block { name, stmts } if name.text == kw::ARMY => {
            (stmts.iter().collect(), range(e.span))
        }
        _ => return None,
    };
    let close = closing_brace(text, &span)?;
    let mut block = ArmyBlock {
        indent: format!("{}    ", line_indent(text, span.start)),
        span,
        close,
        data: ArmyStart::default(),
        templates: Vec::new(),
        divisions: Vec::new(),
        air_wings: Vec::new(),
        production: Vec::new(),
        template_names: Vec::new(),
        others: Vec::new(),
    };
    let mut first_entry = None;
    for s in stmts {
        first_entry.get_or_insert(s.span.start as usize);
        let d = match &s.kind {
            StmtKind::Decl(d) => d,
            StmtKind::Raw(r) => {
                block.data.verbatim.push(raw_text(r));
                block.others.push(range(s.span));
                continue;
            }
            _ => {
                block.others.push(range(s.span));
                continue;
            }
        };
        let entry = entry(text, d);
        let fields = Fields { text, d };
        match d.keyword.text.as_str() {
            kw::TEMPLATE => {
                let key = decl_name(text, d);
                block.template_names.push(
                    fields
                        .name(kw::NAME)
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| key.clone()),
                );
                block.data.templates.push(TemplateStart {
                    name: key,
                    regiments: fields
                        .expr(kw::REGIMENTS)
                        .map(|e| match &e.kind {
                            ExprKind::List(cols) => cols.iter().map(idents).collect(),
                            _ => Vec::new(),
                        })
                        .unwrap_or_default(),
                    support: fields.expr(kw::SUPPORT).map(idents).unwrap_or_default(),
                    names_group: fields.name(kw::NAMES_GROUP),
                    verbatim: fields.raws(),
                });
                block.templates.push(entry);
            }
            kw::DIVISION => {
                block.data.divisions.push(DivisionStart {
                    name: match &d.name {
                        Some(DeclName::Str(s)) => Some(str_text(text, s)),
                        Some(DeclName::Ident(i)) => Some(i.text.clone()),
                        Some(DeclName::Object(_)) | None => None,
                    },
                    name_order: fields.number(kw::NAME_ORDER).map(|n| n as u32),
                    template: fields.name(kw::OF_TEMPLATE).unwrap_or_default(),
                    province: fields.call_id(kw::AT).unwrap_or(0),
                    experience: fields.fraction(kw::EXPERIENCE),
                    equipment: fields.fraction(kw::EQUIPMENT),
                    manpower: fields.fraction(kw::MANPOWER),
                    verbatim: fields.raws(),
                });
                block.divisions.push(entry);
            }
            kw::AIR_WING => {
                block.data.air_wings.push(AirWingStart {
                    state: fields.call_id(kw::AT).unwrap_or(0),
                    equipment: fields.name(kw::EQUIPMENT).unwrap_or_default(),
                    amount: fields.number(kw::AMOUNT).unwrap_or(0.0) as u32,
                    name: fields.name(kw::NAME),
                    creator: fields.name(kw::CREATOR),
                    design: fields.name(kw::DESIGN),
                    owner: fields.name(kw::OWNER),
                    ace: fields.block_raw(kw::ACE),
                    verbatim: fields.raws(),
                });
                block.air_wings.push(entry);
            }
            kw::PRODUCTION => {
                block.data.production.push(ProductionStart {
                    equipment: fields.name(kw::EQUIPMENT).unwrap_or_default(),
                    factories: fields.number(kw::FACTORIES).unwrap_or(1.0) as u32,
                    variant: fields.name(kw::DESIGN),
                    progress: fields.fraction(kw::PROGRESS),
                    efficiency: fields.number(kw::EFFICIENCY).map(|n| n as u32),
                    creator: fields.name(kw::CREATOR),
                    manufacturer: fields.name(kw::MANUFACTURER),
                    amount: fields.number(kw::AMOUNT).map(|n| n as u32),
                    name: fields.name(kw::NAME),
                    verbatim: fields.raws(),
                });
                block.production.push(entry);
            }
            _ => block.others.push(range(s.span)),
        }
    }
    if let Some(first) = first_entry {
        block.indent = line_indent(text, first);
    }
    Some(block)
}

fn entry(text: &str, d: &GenericDecl) -> Entry {
    let span = range(d.span);
    let (open, close) = match &d.body {
        Some(_) => (opening_brace(text, &span), closing_brace(text, &span)),
        None => (None, None),
    };
    let mut fields = BTreeMap::new();
    for e in d.body.iter().flatten() {
        if let BodyEntryKind::Field { key, value } = &e.kind {
            fields.insert(key.text.clone(), (range(e.span), range(value.span)));
        }
    }
    let one_line = match (open, close) {
        (Some(o), Some(c)) => !text[o..c].contains('\n'),
        _ => false,
    };
    Entry {
        name: d.name.as_ref().map(|n| match n {
            DeclName::Ident(i) => range(i.span),
            DeclName::Str(s) => range(s.span),
            DeclName::Object(e) => range(e.span),
        }),
        span,
        open,
        close,
        fields,
        one_line,
    }
}

struct Fields<'a> {
    text: &'a str,
    d: &'a GenericDecl,
}

impl<'a> Fields<'a> {
    fn expr(&self, key: &str) -> Option<&'a Expr> {
        self.d.body.iter().flatten().find_map(|e| match &e.kind {
            BodyEntryKind::Field { key: k, value } if k.text == key => Some(value),
            _ => None,
        })
    }

    /// An identifier, path (`game.x` → `x`) or string value.
    fn name(&self, key: &str) -> Option<String> {
        let e = self.expr(key)?;
        Some(match &e.kind {
            ExprKind::Path(p) => {
                let s: Vec<&str> = p.iter().map(|i| i.text.as_str()).collect();
                kw::strip_game(&s.join(".")).to_owned()
            }
            ExprKind::Str(s) => str_text(self.text, s),
            _ => kw::strip_game(slice(self.text, e.span.start, e.span.end)).to_owned(),
        })
    }

    /// The `paradox { … }` parts of the body, as Paradox text.
    fn raws(&self) -> Vec<String> {
        self.d
            .body
            .iter()
            .flatten()
            .filter_map(|e| match &e.kind {
                BodyEntryKind::Stmt(Stmt {
                    kind: StmtKind::Raw(r),
                    ..
                }) => Some(raw_text(r)),
                _ => None,
            })
            .collect()
    }

    /// The Paradox text inside block `name { paradox { … } }` (`ace`).
    fn block_raw(&self, name: &str) -> Option<String> {
        self.d.body.iter().flatten().find_map(|e| match &e.kind {
            BodyEntryKind::Block { name: n, stmts } if n.text == name => {
                let parts: Vec<String> = stmts
                    .iter()
                    .filter_map(|s| match &s.kind {
                        StmtKind::Raw(r) => Some(raw_text(r)),
                        _ => None,
                    })
                    .collect();
                Some(parts.join("\n"))
            }
            _ => None,
        })
    }

    fn number(&self, key: &str) -> Option<f64> {
        number(self.expr(key)?)
    }

    /// A percentage (`10%`) or plain fraction (`0.1`) as 0.0–1.0.
    fn fraction(&self, key: &str) -> Option<f64> {
        let e = self.expr(key)?;
        match &e.kind {
            ExprKind::Percent(t) => Some(*t as f64 / 1000.0),
            _ => number(e),
        }
    }

    /// `Province(6446)` → 6446.
    fn call_id(&self, key: &str) -> Option<u32> {
        let e = self.expr(key)?;
        match &e.kind {
            ExprKind::Call { args, .. } => args.first().and_then(|a| int_of(&a.value)),
            _ => int_of(e),
        }
    }
}

fn number(e: &Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::Int(i) => Some(*i as f64),
        ExprKind::Decimal(t) => Some(*t as f64 / 1000.0),
        ExprKind::Percent(t) => Some(*t as f64 / 1000.0),
        _ => None,
    }
}

/// A `paradox { … }` block's text: blank lines at the ends dropped, the
/// common indentation removed.
pub fn raw_text(r: &RawBlock) -> String {
    let lines: Vec<&str> = r.text.lines().collect();
    let first = lines.iter().position(|l| !l.trim().is_empty());
    let last = lines.iter().rposition(|l| !l.trim().is_empty());
    let (Some(first), Some(last)) = (first, last) else {
        return String::new();
    };
    let lines = &lines[first..=last];
    let cut = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| l.get(cut..).unwrap_or(l.trim_start()).trim_end())
        .collect::<Vec<_>>()
        .join("\n")
}

fn int_of(e: &Expr) -> Option<u32> {
    match &e.kind {
        ExprKind::Int(i) => u32::try_from(*i).ok(),
        ExprKind::Call { args, .. } => args.first().and_then(|a| int_of(&a.value)),
        _ => None,
    }
}

/// The identifiers of a list (`[infantry, game.x]`).
fn idents(e: &Expr) -> Vec<String> {
    match &e.kind {
        ExprKind::List(items) => items
            .iter()
            .filter_map(|i| match &i.kind {
                ExprKind::Path(p) => {
                    let s: Vec<&str> = p.iter().map(|i| i.text.as_str()).collect();
                    Some(kw::strip_game(&s.join(".")).to_owned())
                }
                ExprKind::Str(s) => s.parts.iter().find_map(|p| match p {
                    StrPart::Text(t) => Some(t.clone()),
                    _ => None,
                }),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}
