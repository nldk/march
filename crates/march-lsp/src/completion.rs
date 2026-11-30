//! Completion from the language's keywords and attributes, the pack's
//! constructs and data, and the enclosing declaration's schema.

use crate::analysis::Document;
use crate::pack::{
    ATTRIBUTES, BUILTIN_TYPES, KEYWORDS, PREDECLARED, PackInfo, call_markdown, call_signature,
    property_markdown, property_type,
};
use crate::walk::decl_chain;
use lsp_types::{CompletionItem, CompletionItemKind, Documentation, MarkupContent, MarkupKind};
use march_diagnostics::FileId;
use march_syntax::lexer::{TokenKind, lex};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ctx {
    /// After `@`.
    Attribute,
    /// After `.`.
    Member,
    General,
    /// Inside a comment or string: nothing to offer.
    None,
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
        Some(b'.') => Ctx::Member,
        _ => Ctx::General,
    }
}

struct Items {
    seen: HashSet<String>,
    out: Vec<CompletionItem>,
}

impl Items {
    fn add(&mut self, label: &str, kind: CompletionItemKind, detail: String, doc: Option<String>) {
        if !self.seen.insert(label.to_owned()) {
            return;
        }
        self.out.push(CompletionItem {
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
}

/// Names of project symbols offered everywhere: (name, kind, detail).
pub type ProjectNames<'a> = &'a [(String, CompletionItemKind, String)];

/// `scope`: the scope type at the cursor when the semantic layer knows it;
/// pack members are then limited to that scope.
pub fn complete(
    doc: &Document,
    pack: Option<&PackInfo>,
    project: ProjectNames<'_>,
    offset: u32,
    scope: Option<&str>,
) -> Vec<CompletionItem> {
    let mut items = Items {
        seen: HashSet::new(),
        out: Vec::new(),
    };
    match context(doc, offset) {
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
        Ctx::Member => {
            if let Some(pack) = pack {
                pack_members(&mut items, pack, scope);
            }
        }
        Ctx::General => {
            if let Some(pack) = pack {
                schema_entries(&mut items, doc, pack, offset);
            }
            for kw in KEYWORDS {
                items.add(kw, CompletionItemKind::KEYWORD, String::new(), None);
            }
            if let Some(pack) = pack {
                for c in &pack.constructs {
                    items.add(
                        &c.keyword,
                        CompletionItemKind::KEYWORD,
                        format!("construct {}", c.keyword),
                        Some(c.markdown()),
                    );
                }
                pack_members(&mut items, pack, scope);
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
                        items.add(
                            v,
                            CompletionItemKind::ENUM_MEMBER,
                            format!("{} ({game})", e.name),
                            None,
                        );
                    }
                }
            }
            for t in BUILTIN_TYPES {
                items.add(t, CompletionItemKind::CLASS, "type".into(), None);
            }
            for p in PREDECLARED {
                items.add(p, CompletionItemKind::VARIABLE, "scope".into(), None);
            }
            for (name, kind, detail) in project {
                items.add(name, *kind, detail.clone(), None);
            }
        }
    }
    items.out
}

/// Things written after a scope or as a statement: properties, effects,
/// triggers, links and iterators.
fn pack_members(items: &mut Items, pack: &PackInfo, scope: Option<&str>) {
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
    for e in data.effects.iter().filter(|e| call_in_scope(&e.scopes)) {
        items.add(
            &e.march_name,
            CompletionItemKind::FUNCTION,
            format!("effect {}", call_signature(e)),
            Some(call_markdown("effect", e)),
        );
    }
    for t in data.triggers.iter().filter(|t| call_in_scope(&t.scopes)) {
        items.add(
            &t.march_name,
            CompletionItemKind::FUNCTION,
            format!("trigger {}", call_signature(t)),
            Some(call_markdown("trigger", t)),
        );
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

/// Fields, clauses, blocks and children of the innermost declaration
/// around `offset` whose keyword names a construct.
fn schema_entries(items: &mut Items, doc: &Document, pack: &PackInfo, offset: u32) {
    let chain = decl_chain(&doc.ast, offset);
    let Some(c) = chain
        .iter()
        .rev()
        .find_map(|d| pack.construct(&d.keyword.text))
    else {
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
}
