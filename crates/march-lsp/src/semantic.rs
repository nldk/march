//! Semantic tokens for identifiers whose meaning the TextMate grammar cannot
//! know: construct keywords, pack effects/triggers/properties, scope types,
//! project functions and classes. Comments, strings, numbers and real
//! keywords are left to the grammar.

use crate::analysis::Document;
use crate::pack::{BUILTIN_TYPES, PackInfo};
use crate::symbols::SymKind;
use lsp_types::{SemanticToken, SemanticTokenModifier, SemanticTokenType, SemanticTokensLegend};
use march_diagnostics::FileId;
use march_sema::SymbolTable;
use march_sema::symbols::{DefInfo, DefKind, PackKind, Target};
use march_syntax::lexer::{TokenKind, lex};
use std::collections::HashMap;

const TYPES: &[SemanticTokenType] = &[
    SemanticTokenType::KEYWORD,
    SemanticTokenType::FUNCTION,
    SemanticTokenType::PROPERTY,
    SemanticTokenType::TYPE,
    SemanticTokenType::DECORATOR,
    SemanticTokenType::CLASS,
    SemanticTokenType::ENUM_MEMBER,
    SemanticTokenType::NAMESPACE,
    SemanticTokenType::MACRO,
    SemanticTokenType::PARAMETER,
    SemanticTokenType::VARIABLE,
    SemanticTokenType::METHOD,
    SemanticTokenType::EVENT,
];

const MODIFIERS: &[SemanticTokenModifier] = &[
    SemanticTokenModifier::DECLARATION,
    SemanticTokenModifier::READONLY,
    SemanticTokenModifier::DEFAULT_LIBRARY,
];

const DECLARATION: u32 = 1;
const READONLY: u32 = 2;
const DEFAULT_LIBRARY: u32 = 4;

pub fn legend() -> SemanticTokensLegend {
    SemanticTokensLegend {
        token_types: TYPES.to_vec(),
        token_modifiers: MODIFIERS.to_vec(),
    }
}

/// Token type and modifiers of what the checker resolved at `start`.
fn resolved(table: &SymbolTable, file: FileId, start: u32) -> Option<(SemanticTokenType, u32)> {
    use SemanticTokenType as T;
    let kind_of = |d: &DefInfo| match &d.kind {
        DefKind::Function => (T::FUNCTION, 0),
        DefKind::Method => (T::METHOD, 0),
        DefKind::Class => (T::CLASS, 0),
        DefKind::Const | DefKind::Extern => (T::VARIABLE, READONLY),
        DefKind::ExtendVar => (T::PROPERTY, 0),
        DefKind::Param => (T::PARAMETER, 0),
        DefKind::Local { mutable } => (T::VARIABLE, if *mutable { 0 } else { READONLY }),
        DefKind::Declaration(_) => (T::EVENT, 0),
        DefKind::Construct => (T::KEYWORD, 0),
    };
    if let Some(d) = table.def_at(file, start)
        && d.span.start == start
    {
        let (t, m) = kind_of(d);
        return Some((t, m | DECLARATION));
    }
    let (span, target) = table.target_at(file, start)?;
    if span.start != start {
        return None;
    }
    Some(match target {
        Target::Def(s) => kind_of(table.def(*s)?),
        Target::Pack(p) => (
            match p.kind {
                PackKind::Effect => T::FUNCTION,
                PackKind::Trigger => T::MACRO,
                PackKind::Property => T::PROPERTY,
                PackKind::Link | PackKind::Iterator => T::NAMESPACE,
            },
            DEFAULT_LIBRARY,
        ),
        Target::EnumValue { .. } => (T::ENUM_MEMBER, 0),
        Target::Type(_) => (T::TYPE, DEFAULT_LIBRARY),
        Target::GameObject { .. } => (T::ENUM_MEMBER, READONLY | DEFAULT_LIBRARY),
        Target::Keyword(_) => (T::KEYWORD, 0),
        Target::Builtin(_) => (T::FUNCTION, DEFAULT_LIBRARY),
    })
}

fn index(ty: SemanticTokenType) -> u32 {
    TYPES.iter().position(|t| *t == ty).expect("in legend") as u32
}

fn classify(
    name: &str,
    pack: Option<&PackInfo>,
    project: &HashMap<String, SymKind>,
) -> Option<SemanticTokenType> {
    if let Some(pack) = pack
        && (pack.construct(name).is_some() || pack.extend_construct(name).is_some())
    {
        return Some(SemanticTokenType::KEYWORD);
    }
    match project.get(name) {
        Some(SymKind::Function) => return Some(SemanticTokenType::FUNCTION),
        Some(SymKind::Class) => return Some(SemanticTokenType::CLASS),
        _ => {}
    }
    if BUILTIN_TYPES.contains(&name) {
        return Some(SemanticTokenType::TYPE);
    }
    let data = pack?.data();
    if data.properties.iter().any(|p| p.name == name)
        || data.links.iter().any(|l| l.march_name == name)
        || data.iterators.iter().any(|i| i.march_name == name)
    {
        return Some(SemanticTokenType::PROPERTY);
    }
    if data.effects.iter().any(|e| e.march_name == name)
        || data.triggers.iter().any(|t| t.march_name == name)
    {
        return Some(SemanticTokenType::FUNCTION);
    }
    if data.scopes.iter().any(|s| s.name == name) || data.enums.iter().any(|e| e.name == name) {
        return Some(SemanticTokenType::TYPE);
    }
    if data
        .enums
        .iter()
        .any(|e| e.values.iter().any(|(m, _)| m == name))
    {
        return Some(SemanticTokenType::ENUM_MEMBER);
    }
    None
}

/// Delta-encoded tokens for `doc`, positions in UTF-16.
pub fn tokens(
    doc: &Document,
    file: FileId,
    pack: Option<&PackInfo>,
    project: &HashMap<String, SymKind>,
    table: Option<&SymbolTable>,
) -> Vec<SemanticToken> {
    let (toks, _) = lex(FileId(0), &doc.text);
    let mut out = Vec::new();
    let (mut prev_line, mut prev_start) = (0, 0);
    for (i, t) in toks.iter().enumerate() {
        let TokenKind::Ident(name) = &t.kind else {
            continue;
        };
        let after_at =
            i > 0 && toks[i - 1].kind == TokenKind::At && toks[i - 1].span.end == t.span.start;
        let ty = if after_at {
            Some((SemanticTokenType::DECORATOR, 0))
        } else {
            table
                .and_then(|tab| resolved(tab, file, t.span.start))
                .or_else(|| classify(name, pack, project).map(|t| (t, 0)))
        };
        let Some((ty, modifiers)) = ty else { continue };
        let start = doc.lines.position(t.span.start);
        let end = doc.lines.position(t.span.end);
        let delta_line = start.line - prev_line;
        let delta_start = if delta_line == 0 {
            start.character - prev_start
        } else {
            start.character
        };
        out.push(SemanticToken {
            delta_line,
            delta_start,
            length: end.character - start.character,
            token_type: index(ty),
            token_modifiers_bitset: modifiers,
        });
        (prev_line, prev_start) = (start.line, start.character);
    }
    out
}
