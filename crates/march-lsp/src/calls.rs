//! Calls around a position (found in the tokens, so half-typed calls work)
//! and the signatures of what they call: MARCH functions, class
//! instantiations, pack effects and triggers.

use crate::analysis::Analysis;
use crate::pack::{PackInfo, call_signature, param_name, param_type_text};
use march_diagnostics::FileId;
use march_gamepack::data::{CallDef, ParamType};
use march_sema::symbols::{DefInfo, DefKind, PackKind, RegionMode, Target};
use march_sema::{SymbolTable, Type};
use march_syntax::lexer::{Token, TokenKind, lex};

/// A call whose argument list contains the cursor.
#[derive(Debug, Clone)]
pub struct CallSite {
    /// The callee's name (`addBuildingConstruction`) or keyword (`if`).
    pub name: String,
    pub name_start: u32,
    pub name_end: u32,
    /// `Some(keyword)` for `if (` / `while (` / `for (`.
    pub keyword: bool,
    /// End of the receiver before `.name` (`capital` in `capital.f(`).
    pub recv_end: Option<u32>,
    /// Offset of `(`.
    pub open: u32,
    /// Index of the argument the cursor is in (commas before it).
    pub index: usize,
    /// `name:` already written for the current argument.
    pub named: Option<String>,
    /// Names of named arguments written so far.
    pub used: Vec<String>,
}

fn significant(text: &str) -> Vec<Token> {
    let (tokens, _) = lex(FileId(0), text);
    tokens
        .into_iter()
        .filter(|t| !t.kind.is_trivia() && t.kind != TokenKind::Eof)
        .collect()
}

/// The innermost call whose `(` is before `offset` and not closed before it.
pub fn call_at(text: &str, offset: u32) -> Option<CallSite> {
    let toks = significant(text);
    let before: Vec<&Token> = toks.iter().filter(|t| t.span.end <= offset).collect();
    let mut depth = 0i32;
    let mut commas = Vec::new();
    let mut open = None;
    for (i, t) in before.iter().enumerate().rev() {
        match t.kind {
            TokenKind::RParen | TokenKind::RBracket => depth += 1,
            TokenKind::LBracket => depth -= 1,
            TokenKind::LParen if depth == 0 => {
                open = Some(i);
                break;
            }
            TokenKind::LParen => depth -= 1,
            TokenKind::LBrace | TokenKind::RBrace => return None,
            TokenKind::Comma if depth == 0 => commas.push(i),
            _ => {}
        }
    }
    let open = open?;
    let callee = before.get(open.checked_sub(1)?)?;
    let (name, keyword) = match &callee.kind {
        TokenKind::Ident(n) => (n.clone(), false),
        TokenKind::Kw(k) => (k.as_str().to_owned(), true),
        _ => return None,
    };
    let recv_end =
        (open >= 3 && before[open - 2].kind == TokenKind::Dot).then(|| before[open - 3].span.end);
    // The current argument: after the last comma (or the `(`).
    let arg_start = commas.first().copied().unwrap_or(open) + 1;
    let named = match (before.get(arg_start), before.get(arg_start + 1)) {
        (Some(a), Some(b)) if b.kind == TokenKind::Colon => match &a.kind {
            TokenKind::Ident(n) => Some(n.clone()),
            _ => None,
        },
        _ => None,
    };
    let mut used = Vec::new();
    for w in before[open + 1..].windows(2) {
        if let (TokenKind::Ident(n), TokenKind::Colon) = (&w[0].kind, &w[1].kind) {
            used.push(n.clone());
        }
    }
    Some(CallSite {
        name,
        name_start: callee.span.start,
        name_end: callee.span.end,
        keyword,
        recv_end,
        open: before[open].span.start,
        index: commas.len(),
        named,
        used,
    })
}

#[derive(Debug, Clone)]
pub struct SigParam {
    pub name: String,
    /// `level: Int`.
    pub label: String,
    /// Enum type of the parameter, if it has one.
    pub enum_ty: Option<String>,
}

/// What a call expects.
#[derive(Debug, Clone)]
pub struct Sig {
    pub label: String,
    pub params: Vec<SigParam>,
    pub doc: Option<String>,
}

impl Sig {
    /// The parameter the cursor's argument goes to.
    pub fn active(&self, site: &CallSite) -> Option<usize> {
        match &site.named {
            Some(n) => self.params.iter().position(|p| &p.name == n),
            None => (site.index < self.params.len()).then_some(site.index),
        }
    }
}

fn def_sig(def: &DefInfo, pack: Option<&PackInfo>) -> Option<Sig> {
    if !matches!(
        def.kind,
        DefKind::Function | DefKind::Method | DefKind::Class
    ) {
        return None;
    }
    let is_enum = |t: &str| {
        pack.is_some_and(|p| p.data().enums.iter().any(|e| e.name == t))
            .then(|| t.to_owned())
    };
    Some(Sig {
        label: crate::info::def_head(def),
        params: def
            .params
            .iter()
            .map(|p| SigParam {
                name: p.name.clone(),
                label: match &p.default {
                    Some(d) => format!("{}: {} = {d}", p.name, p.ty),
                    None => format!("{}: {}", p.name, p.ty),
                },
                enum_ty: is_enum(&p.ty),
            })
            .collect(),
        doc: None,
    })
}

pub fn pack_sig(c: &CallDef) -> Sig {
    Sig {
        label: call_signature(c),
        params: c
            .params
            .iter()
            .map(|p| {
                let opt = if p.optional { "?" } else { "" };
                SigParam {
                    name: param_name(p),
                    label: format!("{}{opt}: {}", param_name(p), param_type_text(p)),
                    enum_ty: match &p.ty {
                        ParamType::Enum(e) => Some(e.clone()),
                        _ => None,
                    },
                }
            })
            .collect(),
        doc: (!c.description.is_empty()).then(|| c.description.clone()),
    }
}

/// Scope type of the receiver ending at `end`, or of `this` at `offset`.
pub fn scope_for(
    table: Option<&SymbolTable>,
    file: FileId,
    recv_end: Option<u32>,
    offset: u32,
) -> Option<String> {
    let table = table?;
    match recv_end {
        Some(end) => match &table.expr_ending_at(file, end)?.1.ty {
            Type::Scope(s) => Some(s.clone()),
            _ => None,
        },
        None => table.region_at(file, offset)?.scope.clone(),
    }
}

impl Analysis {
    /// The signature of the call at `site` in file `id`.
    pub fn signature_of(&mut self, id: FileId, site: &CallSite) -> Option<Sig> {
        if site.keyword {
            return None;
        }
        let pack = self.pack_for(id);
        let table = self.table(id);
        if let Some(t) = &table
            && let Some((_, target)) = t.target_at(id, site.name_start)
        {
            match target {
                Target::Def(s) => {
                    if let Some(sig) = t.def(*s).and_then(|d| def_sig(d, pack.as_deref())) {
                        return Some(sig);
                    }
                }
                Target::Pack(p) if matches!(p.kind, PackKind::Effect | PackKind::Trigger) => {
                    let data = pack.as_ref()?.data();
                    let list = if p.kind == PackKind::Effect {
                        &data.effects
                    } else {
                        &data.triggers
                    };
                    if let Some(c) = list.iter().find(|c| c.game_name == p.game_name) {
                        return Some(pack_sig(c));
                    }
                }
                _ => {}
            }
        }
        // Not checked (yet): look the name up.
        if let Some(t) = &table {
            let kinds: &[DefKind] = if site.recv_end.is_some() {
                &[DefKind::Method]
            } else {
                &[DefKind::Function, DefKind::Class]
            };
            if let Some(d) = t
                .defs
                .iter()
                .find(|d| d.name == site.name && kinds.contains(&d.kind))
            {
                return def_sig(d, pack.as_deref());
            }
        }
        let pack = pack?;
        let scope = scope_for(table.as_deref(), id, site.recv_end, site.name_start);
        let triggers_first = table
            .as_deref()
            .and_then(|t| t.region_at(id, site.name_start))
            .is_some_and(|r| r.mode == RegionMode::Trigger);
        let data = pack.data();
        let fits = |c: &&CallDef| {
            c.march_name == site.name
                && (c.scopes.is_empty() || scope.as_ref().is_none_or(|s| c.scopes.contains(s)))
        };
        let (a, b) = if triggers_first {
            (&data.triggers, &data.effects)
        } else {
            (&data.effects, &data.triggers)
        };
        a.iter()
            .find(fits)
            .or_else(|| b.iter().find(fits))
            .map(pack_sig)
    }
}
