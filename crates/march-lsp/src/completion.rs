//! Completion from the language's keywords and attributes, the pack's
//! constructs and data, the enclosing declaration's schema and — with the
//! checker's resolution table — the scope and context at the cursor: after
//! `capital.` the members of `State`, in a trigger context triggers, in an
//! effect context effects, named arguments and enum values inside calls,
//! locals in scope.

use crate::analysis::Document;
use crate::calls::{CallSite, Sig};
use crate::pack::{
    ATTRIBUTES, BUILTIN_TYPES, ConstructInfo, KEYWORDS, PREDECLARED, PackInfo, call_markdown,
    call_signature, property_markdown, property_type,
};
use crate::walk::decl_chain;
use lsp_types::{
    CompletionItem, CompletionItemKind, Documentation, InsertTextFormat, MarkupContent, MarkupKind,
};
use march_diagnostics::FileId;
use march_gamepack::GameData;
use march_sema::SymbolTable;
use march_sema::Type;
use march_sema::symbols::{DefKind, PackKind, RegionMode, Target};
use march_syntax::lexer::{TokenKind, lex};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ctx {
    /// After `@`.
    Attribute,
    /// After `.` (at this offset).
    Member(u32),
    General,
    /// Inside a comment or string: nothing to offer.
    None,
}

/// Which of the pack's calls fit where the cursor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Want {
    Effects,
    Triggers,
    Both,
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn context(doc: &Document, offset: u32) -> Ctx {
    let (tokens, _) = lex(FileId(0), &doc.text);
    for t in &tokens {
        let (s, e) = (t.span.start, t.span.end);
        let inside = match t.kind {
            TokenKind::LineComment | TokenKind::DocComment(_) => s < offset && offset <= e,
            TokenKind::BlockComment | TokenKind::Str(_) | TokenKind::Raw(_) => {
                s < offset && offset < e
            }
            _ => false,
        };
        if inside {
            return Ctx::None;
        }
    }
    let bytes = doc.text.as_bytes();
    let mut i = (offset as usize).min(bytes.len());
    while i > 0 && is_ident_byte(bytes[i - 1]) {
        i -= 1;
    }
    match i.checked_sub(1).map(|j| bytes[j]) {
        Some(b'@') => Ctx::Attribute,
        Some(b'.') => Ctx::Member(i as u32 - 1),
        _ => Ctx::General,
    }
}

struct Items {
    seen: HashSet<String>,
    out: Vec<CompletionItem>,
}

impl Items {
    fn add(&mut self, label: &str, kind: CompletionItemKind, detail: String, doc: Option<String>) {
        self.push(CompletionItem {
            label: label.to_owned(),
            kind: Some(kind),
            detail: (!detail.is_empty()).then_some(detail),
            documentation: doc.map(|value| {
                Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value,
                })
            }),
            ..Default::default()
        });
    }

    fn push(&mut self, item: CompletionItem) {
        if self.seen.insert(item.label.clone()) {
            self.out.push(item);
        }
    }
}

/// Names of project symbols offered everywhere: (name, kind, detail).
pub type ProjectNames<'a> = &'a [(String, CompletionItemKind, String)];

/// Everything completion looks at.
pub struct Env<'a> {
    pub doc: &'a Document,
    pub file: FileId,
    pub pack: Option<&'a PackInfo>,
    pub project: ProjectNames<'a>,
    pub table: Option<&'a SymbolTable>,
    pub game: Option<&'a GameData>,
    /// Scope type from the semantic layer's `scope_at`, if it has one.
    pub scope_hint: Option<String>,
    /// The call around the cursor and its signature.
    pub call: Option<(CallSite, Option<Sig>)>,
}

impl Env<'_> {
    /// Scope type of `this` at `offset`.
    fn scope(&self, offset: u32) -> Option<String> {
        self.scope_hint
            .clone()
            .or_else(|| self.table?.region_at(self.file, offset)?.scope.clone())
    }

    /// Inside a modifier block (`block x: modifier`), per the checker.
    fn in_modifier_block(&self, offset: u32) -> bool {
        self.table
            .and_then(|t| t.region_at(self.file, offset))
            .is_some_and(|r| r.mode == RegionMode::Modifier)
    }

    fn want(&self, offset: u32) -> Want {
        if let Some((site, _)) = &self.call {
            let clause_trigger = self.pack.is_some_and(|pack| {
                decl_chain(&self.doc.ast, offset).iter().rev().any(|d| {
                    pack.construct(&d.keyword.text).is_some_and(|c| {
                        c.clauses
                            .iter()
                            .any(|(n, k)| *n == site.name && k == "trigger")
                    })
                })
            });
            if clause_trigger || (site.keyword && site.name != "for") || site.name == "where" {
                return Want::Triggers;
            }
        }
        match self.table.and_then(|t| t.region_at(self.file, offset)) {
            Some(r) if r.mode == RegionMode::Effect => Want::Effects,
            Some(r) if r.mode == RegionMode::Trigger => Want::Triggers,
            _ => Want::Both,
        }
    }
}

/// The cursor's word follows `extend` (`extend tech|`).
fn after_extend(doc: &Document, offset: u32) -> bool {
    let bytes = doc.text.as_bytes();
    let mut start = (offset as usize).min(bytes.len());
    while start > 0 && is_ident_byte(bytes[start - 1]) {
        start -= 1;
    }
    let (tokens, _) = lex(FileId(0), &doc.text);
    tokens
        .iter()
        .rfind(|t| !t.kind.is_trivia() && t.span.end as usize <= start)
        .is_some_and(|t| matches!(&t.kind, TokenKind::Kw(k) if k.as_str() == "extend"))
}

/// The extendable construct whose game object the cursor's word names
/// (`extend technology inf|`).
fn extend_target<'p>(doc: &Document, offset: u32, pack: &'p PackInfo) -> Option<&'p ConstructInfo> {
    let bytes = doc.text.as_bytes();
    let mut start = (offset as usize).min(bytes.len());
    while start > 0 && is_ident_byte(bytes[start - 1]) {
        start -= 1;
    }
    let (tokens, _) = lex(FileId(0), &doc.text);
    let mut before = tokens
        .iter()
        .filter(|t| !t.kind.is_trivia() && t.span.end as usize <= start)
        .rev();
    let TokenKind::Ident(keyword) = &before.next()?.kind else {
        return None;
    };
    if !matches!(&before.next()?.kind, TokenKind::Kw(k) if k.as_str() == "extend") {
        return None;
    }
    pack.extendable().find(|c| c.keyword == *keyword)
}

/// After `extend <keyword>`: the game objects it can change, the values of
/// its `name object` enum (`extend technology infantry_weapons1`).
fn extend_object_items(
    items: &mut Items,
    construct: &ConstructInfo,
    pack: &PackInfo,
    game: Option<&GameData>,
) {
    let Some(ty) = construct.name_object.as_deref() else {
        return;
    };
    for e in pack.data().enums.iter().filter(|e| e.name == ty) {
        for (v, g) in &e.values {
            items.add(
                v,
                CompletionItemKind::ENUM_MEMBER,
                format!("{ty} ({g})"),
                None,
            );
        }
        let objects = e
            .objects
            .as_ref()
            .and_then(|kind| game?.objects.get(kind))
            .into_iter()
            .flatten();
        for o in objects {
            let detail = if o.name != o.id {
                format!("{ty} {}", o.name)
            } else {
                ty.to_owned()
            };
            items.add(&o.id, CompletionItemKind::CONSTANT, detail, None);
        }
    }
}

/// After `extend`: the constructs that can be extended (`extend technology
/// <game object> { … }`) and the scope types (`extend Country { var … }`).
fn extend_items(items: &mut Items, pack: Option<&PackInfo>) {
    let Some(pack) = pack else { return };
    for c in pack.extendable() {
        items.add(
            &c.keyword,
            CompletionItemKind::KEYWORD,
            format!(
                "extend {} <{}>",
                c.keyword,
                c.name_object.as_deref().unwrap_or("object")
            ),
            Some(c.markdown()),
        );
    }
    for s in &pack.data().scopes {
        items.add(
            &s.name,
            CompletionItemKind::CLASS,
            "scope type".into(),
            None,
        );
    }
}

/// The pack's modifiers by MARCH name, for modifier blocks.
fn modifier_items(items: &mut Items, pack: &PackInfo) {
    for m in &pack.data().modifiers {
        let unit = match m.unit {
            Some(march_gamepack::data::ParamUnit::Percent) => " (%)",
            Some(march_gamepack::data::ParamUnit::Days) => " (days)",
            None => "",
        };
        let label = if m.label.is_empty() {
            String::new()
        } else {
            format!("{} — ", m.label)
        };
        items.add(
            &m.march_name,
            CompletionItemKind::PROPERTY,
            format!("{label}{}{unit}", m.game_name),
            (!m.description.is_empty()).then(|| m.description.clone()),
        );
    }
}

pub fn complete(env: &Env<'_>, offset: u32) -> Vec<CompletionItem> {
    let mut items = Items {
        seen: HashSet::new(),
        out: Vec::new(),
    };
    let doc = env.doc;
    let ctx = context(doc, offset);
    if ctx == Ctx::General
        && let Some(objects) = object_ids(env, offset)
    {
        return objects;
    }
    if ctx == Ctx::General
        && let Some(pack) = env.pack
        && let Some(construct) = extend_target(doc, offset, pack)
    {
        extend_object_items(&mut items, construct, pack, env.game);
        return items.out;
    }
    if ctx == Ctx::General && after_extend(doc, offset) {
        extend_items(&mut items, env.pack);
        return items.out;
    }
    match ctx {
        Ctx::None => {}
        Ctx::Attribute => {
            for (name, sig, desc) in ATTRIBUTES {
                items.add(
                    name,
                    CompletionItemKind::PROPERTY,
                    sig.to_string(),
                    Some(desc.to_string()),
                );
            }
        }
        Ctx::Member(dot) => {
            let scope = receiver_scope(env, dot, offset);
            if let Some(pack) = env.pack {
                let want = env.want(offset);
                project_members(&mut items, env, scope.as_deref());
                pack_members(&mut items, pack, scope.as_deref(), want);
            }
        }
        Ctx::General if env.in_modifier_block(offset) => {
            if let Some(pack) = env.pack {
                modifier_items(&mut items, pack);
            }
        }
        Ctx::General => {
            call_items(&mut items, env);
            snippets(&mut items, env, offset);
            if let Some(pack) = env.pack {
                schema_entries(&mut items, doc, pack, offset);
            }
            locals(&mut items, env, offset);
            for kw in KEYWORDS {
                items.add(kw, CompletionItemKind::KEYWORD, String::new(), None);
            }
            if let Some(pack) = env.pack {
                for c in &pack.constructs {
                    items.add(
                        &c.keyword,
                        CompletionItemKind::KEYWORD,
                        format!("construct {}", c.keyword),
                        Some(c.markdown()),
                    );
                }
                let scope = env.scope(offset);
                project_members(&mut items, env, scope.as_deref());
                pack_members(&mut items, pack, scope.as_deref(), env.want(offset));
                let data = pack.data();
                for s in &data.scopes {
                    items.add(
                        &s.name,
                        CompletionItemKind::CLASS,
                        "scope type".into(),
                        None,
                    );
                }
                for e in &data.enums {
                    items.add(&e.name, CompletionItemKind::ENUM, "enum".into(), None);
                    for (v, game) in &e.values {
                        // Values with scopes (`[[object]]`) say what they are.
                        let doc = data
                            .objects
                            .iter()
                            .find(|o| o.enum_name == e.name && &o.game_name == game)
                            .map(|o| o.description.clone())
                            .filter(|d| !d.is_empty());
                        items.add(
                            v,
                            CompletionItemKind::ENUM_MEMBER,
                            format!("{} ({game})", e.name),
                            doc,
                        );
                    }
                }
                game_objects(&mut items, pack, env.game);
            }
            for t in BUILTIN_TYPES {
                items.add(t, CompletionItemKind::CLASS, "type".into(), None);
            }
            for p in PREDECLARED {
                items.add(p, CompletionItemKind::VARIABLE, "scope".into(), None);
            }
            for (name, kind, detail) in env.project {
                items.add(name, *kind, detail.clone(), None);
            }
        }
    }
    items.out
}

/// Scope type of the value before the `.` at `dot`: from the checker's
/// expression types, else by following the written chain (`capital.owner.`)
/// through locals, `this`'s links and tags.
fn receiver_scope(env: &Env<'_>, dot: u32, offset: u32) -> Option<String> {
    if let Some(t) = env.table
        && let Some((_, e)) = t.expr_ending_at(env.file, dot)
    {
        return match &e.ty {
            Type::Scope(s) => Some(s.clone()),
            _ => None,
        };
    }
    let data = env.pack?.data();
    // Identifiers of the chain, last first.
    let (tokens, _) = lex(FileId(0), &env.doc.text);
    let before: Vec<_> = tokens
        .iter()
        .filter(|t| !t.kind.is_trivia() && t.span.end <= dot)
        .collect();
    let mut chain = Vec::new();
    let mut i = before.len();
    while let Some(t) = i.checked_sub(1).map(|j| before[j]) {
        match &t.kind {
            TokenKind::Ident(n) => chain.push((n.clone(), t.span.start)),
            TokenKind::Kw(k) if k.as_str() == "this" => chain.push(("this".into(), t.span.start)),
            _ => break,
        }
        i -= 1;
        if i == 0 || before[i - 1].kind != TokenKind::Dot {
            break;
        }
        i -= 1;
    }
    chain.reverse();
    let ((first, first_at), rest) = chain.split_first()?;
    let this = env.scope(offset);
    let link = |from: Option<&str>, name: &str| {
        data.links
            .iter()
            .find(|l| l.march_name == *name && from.is_none_or(|f| f == l.from_scope))
            .map(|l| l.to_scope.clone())
    };
    let mut scope = match first.as_str() {
        "this" | "root" => this.clone(),
        _ => {
            let resolved = env.table.and_then(|t| {
                let (_, target) = t.target_at(env.file, *first_at)?;
                match target {
                    Target::Def(s) => match &t.def(*s)?.ty {
                        Some(Type::Scope(s)) => Some(s.clone()),
                        _ => None,
                    },
                    Target::GameObject { kind, .. } => Some(kind.clone()),
                    Target::Pack(p) if p.kind == PackKind::Link => {
                        link(p.scope.as_deref(), &p.march_name)
                    }
                    _ => None,
                }
            });
            let local = || {
                let t = env.table?;
                t.defs
                    .iter()
                    .rev()
                    .find(|d| {
                        d.span.file == env.file
                            && d.span.start < *first_at
                            && d.name == *first
                            && matches!(d.kind, DefKind::Param | DefKind::Local { .. })
                    })
                    .and_then(|d| match &d.ty {
                        Some(Type::Scope(s)) => Some(s.clone()),
                        _ => None,
                    })
            };
            let tag = || {
                let looks_like_tag = first.len() >= 2
                    && first
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
                looks_like_tag
                    .then(|| data.scopes.iter().find(|s| s.bare_literal))
                    .flatten()
                    .map(|s| s.name.clone())
            };
            resolved
                .or_else(local)
                .or_else(|| link(this.as_deref(), first))
                .or_else(|| link(None, first))
                .or_else(tag)
        }
    }?;
    for (name, _) in rest {
        scope = link(Some(&scope), name)?;
    }
    Some(scope)
}

/// `extend` variables and methods of the project on `scope`.
fn project_members(items: &mut Items, env: &Env<'_>, scope: Option<&str>) {
    let Some(table) = env.table else { return };
    for d in &table.defs {
        let fits = d
            .scope
            .as_deref()
            .is_some_and(|s| scope.is_none_or(|x| x == s));
        match d.kind {
            DefKind::ExtendVar if fits => items.add(
                &d.name,
                CompletionItemKind::PROPERTY,
                d.detail.clone(),
                None,
            ),
            DefKind::Method if fits => {
                items.add(&d.name, CompletionItemKind::METHOD, d.detail.clone(), None)
            }
            _ => {}
        }
    }
}

/// Things written after a scope or as a statement: properties, effects,
/// triggers, links and iterators of `scope` (all scopes when unknown).
fn pack_members(items: &mut Items, pack: &PackInfo, scope: Option<&str>, want: Want) {
    let data = pack.data();
    let in_scope = |s: &str| scope.is_none_or(|scope| s == scope);
    let call_in_scope = |scopes: &[String]| {
        scope.is_none_or(|scope| scopes.is_empty() || scopes.iter().any(|s| s == scope))
    };
    for p in data.properties.iter().filter(|p| in_scope(&p.scope)) {
        items.add(
            &p.name,
            CompletionItemKind::PROPERTY,
            format!("{}: {}", p.scope, property_type(p)),
            Some(property_markdown(data, p)),
        );
    }
    if want != Want::Triggers {
        for e in data.effects.iter().filter(|e| call_in_scope(&e.scopes)) {
            items.add(
                &e.march_name,
                CompletionItemKind::FUNCTION,
                format!("effect {}", call_signature(e)),
                Some(call_markdown("effect", e)),
            );
        }
    }
    if want != Want::Effects {
        for t in data.triggers.iter().filter(|t| call_in_scope(&t.scopes)) {
            items.add(
                &t.march_name,
                CompletionItemKind::FUNCTION,
                format!("trigger {}", call_signature(t)),
                Some(call_markdown("trigger", t)),
            );
        }
    }
    for l in data.links.iter().filter(|l| in_scope(&l.from_scope)) {
        items.add(
            &l.march_name,
            CompletionItemKind::FIELD,
            format!("{} → {}", l.from_scope, l.to_scope),
            None,
        );
    }
    for i in data.iterators.iter().filter(|i| in_scope(&i.from_scope)) {
        items.add(
            &i.march_name,
            CompletionItemKind::VARIABLE,
            format!("{} → {} (iterator)", i.from_scope, i.to_scope),
            None,
        );
    }
}

/// Inside a call's parentheses: values of the current parameter's enum,
/// then the named arguments not written yet.
fn call_items(items: &mut Items, env: &Env<'_>) {
    let Some((site, Some(sig))) = &env.call else {
        return;
    };
    let active = sig.active(site);
    if let Some(e) = active
        .and_then(|i| sig.params[i].enum_ty.as_ref())
        .and_then(|e| env.pack?.data().enums.iter().find(|x| &x.name == e))
    {
        for (v, game) in &e.values {
            items.push(CompletionItem {
                label: v.clone(),
                kind: Some(CompletionItemKind::ENUM_MEMBER),
                detail: Some(format!("{} ({game})", e.name)),
                sort_text: Some(format!("0{v}")),
                ..Default::default()
            });
        }
    }
    if site.named.is_some() {
        return;
    }
    for p in &sig.params {
        if site.used.contains(&p.name) {
            continue;
        }
        items.push(CompletionItem {
            label: format!("{}:", p.name),
            kind: Some(CompletionItemKind::FIELD),
            detail: Some(p.label.clone()),
            insert_text: Some(format!("{}: ", p.name)),
            sort_text: Some(format!("1{}", p.name)),
            ..Default::default()
        });
    }
}

/// Parameters and locals defined before the cursor in the same item.
fn locals(items: &mut Items, env: &Env<'_>, offset: u32) {
    let Some(table) = env.table else { return };
    let Some(item) = env
        .doc
        .ast
        .items
        .iter()
        .find(|i| i.span.start <= offset && offset <= i.span.end)
    else {
        return;
    };
    for d in table.defs.iter().rev() {
        let inside =
            d.span.file == env.file && item.span.start <= d.span.start && d.span.end <= offset;
        if inside && matches!(d.kind, DefKind::Param | DefKind::Local { .. }) {
            items.push(CompletionItem {
                label: d.name.clone(),
                kind: Some(CompletionItemKind::VARIABLE),
                detail: Some(crate::info::def_head(d)),
                sort_text: Some(format!("2{}", d.name)),
                ..Default::default()
            });
        }
    }
}

/// Inside the parentheses of a call-form game object (`Province(|`,
/// `State(5|`): its ids from the game data, each with what it is
/// (`Antwerpen · Flanders (6) · urban`), filtered by what is typed (digits
/// of the id, or part of a name). `None` anywhere else.
fn object_ids(env: &Env<'_>, offset: u32) -> Option<Vec<CompletionItem>> {
    let (site, _) = env.call.as_ref()?;
    if site.keyword || site.recv_end.is_some() || site.index != 0 || site.named.is_some() {
        return None;
    }
    let (pack, game) = (env.pack?, env.game?);
    let kind = crate::hover::call_form_scopes(pack, game).find(|k| *k == site.name)?;
    let text = env.doc.text.as_bytes();
    let mut start = (offset as usize).min(text.len());
    while start > 0 && is_ident_byte(text[start - 1]) {
        start -= 1;
    }
    let typed = String::from_utf8_lossy(&text[start..offset as usize]).to_lowercase();
    let digits = typed.bytes().all(|b| b.is_ascii_digit());
    let mut out = Vec::new();
    for o in game.objects.get(kind).into_iter().flatten() {
        let detail = crate::hover::object_detail(game, o);
        let hit = typed.is_empty()
            || if digits {
                o.id.starts_with(&typed)
            } else {
                detail.to_lowercase().contains(&typed)
            };
        if !hit {
            continue;
        }
        let width = 8usize.saturating_sub(o.id.len());
        out.push(CompletionItem {
            label: o.id.clone(),
            kind: Some(CompletionItemKind::CONSTANT),
            detail: (!detail.is_empty()).then(|| detail.clone()),
            label_details: Some(lsp_types::CompletionItemLabelDetails {
                detail: None,
                description: (!detail.is_empty()).then_some(detail.clone()),
            }),
            // Typing a name finds the id; ids sort numerically.
            filter_text: Some(format!("{} {detail}", o.id)),
            sort_text: Some(format!("{}{}", "0".repeat(width), o.id)),
            insert_text: Some(o.id.clone()),
            ..Default::default()
        });
    }
    Some(out)
}

/// Tags and named game objects (`BEL`, `Brabant`) from the game data.
fn game_objects(items: &mut Items, pack: &PackInfo, game: Option<&GameData>) {
    let Some(game) = game else { return };
    for s in pack.data().scopes.iter().filter(|s| s.bare_literal) {
        for o in game.objects.get(&s.name).into_iter().flatten() {
            items.add(
                &o.id,
                CompletionItemKind::CONSTANT,
                format!("{} {}", s.name, o.name),
                None,
            );
        }
    }
    for (kind, objs) in &game.objects {
        for o in objs {
            if let Some(n) = o.props.get("march_name") {
                items.add(
                    n,
                    CompletionItemKind::CONSTANT,
                    format!("{kind} {}", o.id),
                    None,
                );
            }
        }
    }
}

const SNIPPETS: &[(&str, &str)] = &[
    (
        "event",
        "event ${1:Name} for Country ${2:TAG} {\n\ttitle = \"${3:Title}\"\n\tdesc = \"${4:Description}\"\n\n\toption \"${5:OK}\" {\n\t\t$0\n\t}\n}",
    ),
    (
        "focusTree",
        "focusTree ${1:Name} for ${2:TAG} {\n\tfocus ${3:First} {\n\t\tname = \"${4:Name}\"\n\t\ttime = 70 days\n\t\treward {\n\t\t\t$0\n\t\t}\n\t}\n}",
    ),
    (
        "focus",
        "focus ${1:Name} {\n\tname = \"${2:Name}\"\n\ttime = 70 days\n\treward {\n\t\t$0\n\t}\n}",
    ),
    ("option", "option \"${1:OK}\" {\n\t$0\n}"),
    ("setup", "setup ${1:TAG} {\n\t$0\n}"),
    (
        "class",
        "class ${1:Name}(${2:param}: ${3:State}) {\n\t$0\n}",
    ),
    ("effect", "effect ${1:name}($2) {\n\t$0\n}"),
    ("trigger", "trigger ${1:name}($2) -> Bool {\n\treturn $0\n}"),
];

/// Snippets for what may be declared here: top-level constructs, classes
/// and functions at the top level; children of the enclosing construct.
fn snippets(items: &mut Items, env: &Env<'_>, offset: u32) {
    let chain = decl_chain(&env.doc.ast, offset);
    let top = !env
        .doc
        .ast
        .items
        .iter()
        .any(|i| i.span.start < offset && offset < i.span.end);
    let allowed = |name: &str| -> bool {
        if top {
            return matches!(
                name,
                "class" | "effect" | "trigger" | "event" | "focusTree" | "setup"
            );
        }
        let parent = chain.iter().rev().find_map(|d| env.pack?.construct_of(d));
        parent.is_some_and(|c| c.children.iter().any(|x| x == name))
    };
    for (name, body) in SNIPPETS {
        if !allowed(name) {
            continue;
        }
        items.push(CompletionItem {
            label: (*name).to_owned(),
            kind: Some(CompletionItemKind::SNIPPET),
            detail: Some(format!("{name} … (snippet)")),
            insert_text: Some((*body).to_owned()),
            insert_text_format: Some(InsertTextFormat::SNIPPET),
            ..Default::default()
        });
    }
}

/// Fields, clauses, blocks and children of the innermost declaration
/// around `offset` whose keyword names a construct.
fn schema_entries(items: &mut Items, doc: &Document, pack: &PackInfo, offset: u32) {
    let chain = decl_chain(&doc.ast, offset);
    let Some(c) = chain.iter().rev().find_map(|d| pack.construct_of(d)) else {
        return;
    };
    for (name, ty, _) in &c.fields {
        items.add(
            name,
            CompletionItemKind::FIELD,
            format!("field {name}: {ty}"),
            None,
        );
    }
    for (name, kind) in &c.clauses {
        items.add(
            name,
            CompletionItemKind::METHOD,
            format!("clause {name}({kind})"),
            None,
        );
    }
    for (name, kind) in &c.blocks {
        items.add(
            name,
            CompletionItemKind::MODULE,
            format!("block {name} ({kind})"),
            None,
        );
    }
    for child in &c.children {
        let doc = pack.construct(child).map(|c| c.markdown());
        items.add(
            child,
            CompletionItemKind::KEYWORD,
            format!("construct {child}"),
            doc,
        );
    }
    for (section, ty) in &c.sections {
        items.add(
            section,
            CompletionItemKind::KEYWORD,
            format!("section {section} <{ty}> {{ … }}"),
            Some(format!(
                "`{section} <{ty}> {{ … }}`: the same entries as `{}`",
                c.keyword
            )),
        );
    }
}
