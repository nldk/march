//! Folding ranges, document links, workspace symbols and inlay hints.

use crate::analysis::{Analysis, Origin};
use crate::symbols::flatten;
use march_diagnostics::{FileId, Span};
use march_sema::symbols::{DefKind, PackKind, Target};
use march_syntax::lexer::{Token, TokenKind, lex};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FoldKind {
    Region,
    Comment,
    Imports,
}

/// Which inlay hints to show (`march.inlayHints.*` settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlayConfig {
    /// Generated game IDs after declaration names.
    pub generated_ids: bool,
    /// Parameter names before positional arguments.
    pub parameter_names: bool,
}

impl Default for InlayConfig {
    fn default() -> Self {
        InlayConfig {
            generated_ids: true,
            parameter_names: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub offset: u32,
    pub label: String,
    /// A parameter name (else a type-like annotation).
    pub parameter: bool,
    pub tooltip: String,
}

fn significant(text: &str) -> Vec<Token> {
    let (tokens, _) = lex(FileId(0), text);
    tokens
        .into_iter()
        .filter(|t| t.kind != TokenKind::Eof)
        .collect()
}

/// Whether `query`'s characters appear in `name` in order (ignoring case).
fn fuzzy(query: &str, name: &str) -> bool {
    let mut chars = name.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .flat_map(char::to_lowercase)
        .all(|q| chars.any(|c| c == q))
}

impl Analysis {
    /// Folding ranges as (start offset, end offset, kind): braces spanning
    /// lines, `paradox { }` blocks, block comments, runs of line comments
    /// and of imports.
    pub fn folding(&self, id: FileId) -> Vec<(u32, u32, FoldKind)> {
        let doc = self.doc(id);
        let text = &doc.text;
        let line = |o: u32| doc.lines.position(o).line;
        let toks = significant(text);
        let mut out = Vec::new();
        let mut open = Vec::new();
        for t in &toks {
            match t.kind {
                TokenKind::LBrace => open.push(t.span.start),
                TokenKind::RBrace => {
                    if let Some(s) = open.pop() {
                        out.push((s, t.span.start, FoldKind::Region));
                    }
                }
                TokenKind::Raw(_) => out.push((t.span.start, t.span.end, FoldKind::Region)),
                TokenKind::BlockComment => out.push((t.span.start, t.span.end, FoldKind::Comment)),
                _ => {}
            }
        }
        // Runs of line comments and of imports.
        let mut runs: Vec<(u32, u32, FoldKind)> = Vec::new();
        for t in &toks {
            let kind = match &t.kind {
                TokenKind::LineComment | TokenKind::DocComment(_) => Some(FoldKind::Comment),
                TokenKind::Kw(k) if k.as_str() == "import" => Some(FoldKind::Imports),
                _ => None,
            };
            let last = runs.last_mut();
            match (kind, last) {
                (Some(k), Some(r)) if r.2 == k && line(t.span.start) <= line(r.1) + 1 => {
                    r.1 = t.span.end;
                }
                (Some(k), _) => runs.push((t.span.start, t.span.end, k)),
                // The rest of an import line.
                (None, Some(r)) if r.2 == FoldKind::Imports && line(t.span.start) == line(r.1) => {
                    r.1 = t.span.end;
                }
                (None, _) => {}
            }
        }
        out.extend(runs);
        out.retain(|(s, e, _)| line(*e) > line(*s));
        out.sort();
        out
    }

    /// `@file("…")` paths of top-level `paradox { }` blocks, linked to the
    /// file the last build wrote (`target/default/<mod id>/<path>`).
    pub fn document_links(&self, id: FileId) -> Vec<(Span, PathBuf)> {
        let Some((root, Some(mod_id))) = self.project_of(id) else {
            return Vec::new();
        };
        let base = root
            .join("target")
            .join(march_build::variant::DEFAULT_VARIANT)
            .join(mod_id);
        let toks: Vec<Token> = significant(&self.doc(id).text)
            .into_iter()
            .filter(|t| !t.kind.is_trivia())
            .collect();
        let mut out = Vec::new();
        for w in toks.windows(4) {
            let (TokenKind::At, TokenKind::Ident(n), TokenKind::LParen, TokenKind::Str(segs)) =
                (&w[0].kind, &w[1].kind, &w[2].kind, &w[3].kind)
            else {
                continue;
            };
            if n != "file" {
                continue;
            }
            let path: String = segs
                .iter()
                .map(|s| match s {
                    march_syntax::lexer::StrSeg::Text(t) => t.as_str(),
                    _ => "",
                })
                .collect();
            let target = base.join(&path);
            if !path.is_empty() && target.exists() {
                let s = w[3].span;
                out.push((Span::new(id, s.start + 1, s.end.saturating_sub(1)), target));
            }
        }
        out
    }

    /// Declarations of the project files matching `query` (fuzzy):
    /// (file, name, detail, kind, span of the name).
    pub fn workspace_symbols(
        &self,
        query: &str,
    ) -> Vec<(FileId, String, String, crate::symbols::SymKind, Span)> {
        let mut out = Vec::new();
        for (id, doc) in self.files() {
            if matches!(doc.origin, Origin::PackLib(_)) {
                continue;
            }
            for s in flatten(&doc.symbols) {
                if s.referable && fuzzy(query, &s.name) {
                    out.push((id, s.name.clone(), s.detail.clone(), s.kind, s.name_span));
                }
            }
        }
        out.truncate(500);
        out
    }

    /// Inlay hints for `[start, end)` of `id`.
    pub fn inlay_hints(&mut self, id: FileId, start: u32, end: u32, cfg: InlayConfig) -> Vec<Hint> {
        let Some(table) = self.table(id) else {
            return Vec::new();
        };
        let pack = self.pack_for(id);
        let mut out = Vec::new();
        let within = |s: &Span| s.file == id && s.start >= start && s.end <= end;
        if cfg.generated_ids {
            for d in table.defs.iter().filter(|d| within(&d.span)) {
                let named = matches!(d.kind, DefKind::Declaration(_)) && !d.name.is_empty();
                if !named || d.generated_ids.is_empty() {
                    continue;
                }
                let mut label = d
                    .generated_ids
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                if d.generated_ids.len() > 3 {
                    label.push_str(", …");
                }
                out.push(Hint {
                    offset: d.span.end,
                    label,
                    parameter: false,
                    tooltip: "generated game ID".into(),
                });
            }
        }
        if cfg.parameter_names {
            let toks: Vec<Token> = significant(&self.doc(id).text)
                .into_iter()
                .filter(|t| !t.kind.is_trivia())
                .collect();
            for i in 0..toks.len().saturating_sub(1) {
                let (name_tok, open) = (&toks[i], &toks[i + 1]);
                if !matches!(name_tok.kind, TokenKind::Ident(_))
                    || open.kind != TokenKind::LParen
                    || name_tok.span.start < start
                    || name_tok.span.end > end
                {
                    continue;
                }
                let Some((_, target)) = table.target_at(id, name_tok.span.start) else {
                    continue;
                };
                let names: Vec<String> = match target {
                    Target::Def(s) => match table.def(*s) {
                        Some(d)
                            if matches!(
                                d.kind,
                                DefKind::Function | DefKind::Method | DefKind::Class
                            ) =>
                        {
                            d.params.iter().map(|p| p.name.clone()).collect()
                        }
                        _ => continue,
                    },
                    Target::Pack(p) if matches!(p.kind, PackKind::Effect | PackKind::Trigger) => {
                        let Some(pack) = &pack else { continue };
                        let data = pack.data();
                        let list = if p.kind == PackKind::Effect {
                            &data.effects
                        } else {
                            &data.triggers
                        };
                        let Some(c) = list.iter().find(|c| c.game_name == p.game_name) else {
                            continue;
                        };
                        if c.params.len() < 2 {
                            continue;
                        }
                        c.params.iter().map(crate::pack::param_name).collect()
                    }
                    _ => continue,
                };
                let text = &self.doc(id).text;
                for (n, arg) in args_of(&toks, i + 1).into_iter().enumerate() {
                    let Some(name) = names.get(n) else { break };
                    let first = &toks[arg.0];
                    let named = matches!(first.kind, TokenKind::Ident(_))
                        && toks
                            .get(arg.0 + 1)
                            .is_some_and(|t| t.kind == TokenKind::Colon);
                    if named {
                        break;
                    }
                    let arg_text = &text[first.span.start as usize..toks[arg.1].span.end as usize];
                    if arg_text == name {
                        continue;
                    }
                    out.push(Hint {
                        offset: first.span.start,
                        label: format!("{name}:"),
                        parameter: true,
                        tooltip: String::new(),
                    });
                }
            }
        }
        out.sort_by_key(|h| h.offset);
        out
    }
}

/// Arguments of the call whose `(` is `toks[open]`: (first, last) token
/// indices of each non-empty argument.
fn args_of(toks: &[Token], open: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = open + 1;
    for (i, t) in toks.iter().enumerate().skip(open + 1) {
        match t.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace if depth > 0 => depth -= 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                if i > start {
                    out.push((start, i - 1));
                }
                return out;
            }
            TokenKind::Comma if depth == 0 => {
                if i > start {
                    out.push((start, i - 1));
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    out
}
