//! Type-aware answers from the checker's resolution table
//! ([`march_sema::SymbolTable`]): what the identifier at a position is, and
//! the hover text for it.

use crate::analysis::Analysis;
use crate::pack::{PackInfo, call_markdown, property_markdown};
use march_diagnostics::{FileId, Span};
use march_gamepack::GameData;
use march_sema::symbols::{DefInfo, DefKind, ExprInfo, PackKind, PackRef, Target};
use march_sema::{SymbolTable, Type};
use std::sync::Arc;

/// The identifier at a position, resolved.
pub struct Resolved {
    pub table: Arc<SymbolTable>,
    /// The identifier under the cursor.
    pub span: Span,
    pub target: Target,
}

impl Resolved {
    /// The definition it names, when that is in source.
    pub fn def(&self) -> Option<&DefInfo> {
        match &self.target {
            Target::Def(s) => self.table.def(*s),
            _ => None,
        }
    }
}

impl Analysis {
    /// What the identifier at `offset` is: a definition's own name or a use.
    pub fn resolve(&mut self, id: FileId, offset: u32) -> Option<Resolved> {
        let table = self.table(id)?;
        if let Some(d) = table.def_at(id, offset) {
            let span = d.span;
            return Some(Resolved {
                table,
                span,
                target: Target::Def(span),
            });
        }
        let (span, t) = table.target_at(id, offset)?;
        let target = t.clone();
        Some(Resolved {
            table,
            span,
            target,
        })
    }

    /// Hover markdown from the resolution table, with the range it covers.
    pub fn typed_hover(&mut self, id: FileId, offset: u32) -> Option<(String, u32, u32)> {
        let pack = self.pack_for(id);
        let r = self.resolve(id, offset);
        let table = match &r {
            Some(r) => r.table.clone(),
            None => self.table(id)?,
        };
        let game = self.game(id);
        let mut parts = Vec::new();
        let span = match &r {
            Some(r) => {
                parts.extend(target_markdown(r, pack.as_deref(), game.as_deref()));
                r.span
            }
            None => {
                let word = crate::hover::word_at(&self.doc(id).text, offset)?;
                Span::new(id, word.start, word.end)
            }
        };
        // The expression ending at this identifier (`stability`,
        // `capital.civilianFactories`).
        let expr = table
            .exprs
            .iter()
            .filter(|(s, _)| s.file == id && s.end == span.end && s.start <= span.start)
            .min_by_key(|(s, _)| s.end - s.start);
        if let Some((_, e)) = expr {
            parts.push(expr_line(e));
        }
        (!parts.is_empty()).then(|| (parts.join("\n\n---\n\n"), span.start, span.end))
    }
}

/// "`Percent` · runtime · `Country` scope".
pub fn expr_line(e: &ExprInfo) -> String {
    let mut s = format!("Type `{}`", e.ty);
    match (&e.value, e.constant) {
        (Some(v), _) => s.push_str(&format!(" · compile-time value `{v}`")),
        (None, true) => s.push_str(" · compile-time"),
        (None, false) => s.push_str(" · runtime (read in the game)"),
    }
    if let Some(scope) = &e.scope {
        s.push_str(&format!(" · in `{scope}` scope"));
    }
    s
}

fn code(s: &str) -> String {
    format!("```march\n{s}\n```")
}

/// Markdown for what `r` names.
fn target_markdown(
    r: &Resolved,
    pack: Option<&PackInfo>,
    game: Option<&GameData>,
) -> Option<String> {
    match &r.target {
        Target::Def(s) => {
            let def = r.table.def(*s)?;
            if def.kind == DefKind::Construct {
                return pack
                    .and_then(|p| p.construct(&def.name))
                    .map(|c| c.markdown());
            }
            Some(def_markdown(def))
        }
        Target::Pack(p) => pack.and_then(|pack| pack_markdown(pack, p)),
        Target::EnumValue { ty, value, game } => Some(format!(
            "{}\ngame: `{game}`",
            code(&format!("{ty}.{value}"))
        )),
        Target::Type(n) => {
            let word = crate::hover::Word {
                start: 0,
                end: 0,
                text: n.clone(),
                attribute: false,
                after_extend: false,
            };
            crate::hover::describe(&word, pack)
        }
        Target::GameObject { kind, id } => {
            // A named state (`Brabant`): its owner and category too.
            if kind != "Country"
                && let Some(md) = game.and_then(|g| crate::hover::object_markdown(g, kind, id))
            {
                return Some(md);
            }
            let name = game
                .and_then(|g| g.objects.get(kind))
                .and_then(|objs| objs.iter().find(|o| &o.id == id))
                .map(|o| o.name.clone())
                .filter(|n| !n.is_empty());
            let mut s = code(&format!("{kind} {id}"));
            if let Some(n) = name {
                s.push_str(&format!("\n{n}"));
            }
            Some(s)
        }
        Target::Keyword(k) => Some(format!(
            "{}\n{}",
            code(k),
            match k.as_str() {
                "root" => "The scope the outermost block started in (`ROOT`).",
                "prev" => "The scope one level up (`PREV`).",
                _ => "The scope that fired this (`FROM`).",
            }
        )),
        Target::Builtin(b) => Some(format!("{}\nBuilt in.", code(b))),
    }
}

/// The pack entry `p` describes.
pub fn pack_markdown(pack: &PackInfo, p: &PackRef) -> Option<String> {
    let data = pack.data();
    match p.kind {
        PackKind::Effect => data
            .effects
            .iter()
            .find(|c| c.game_name == p.game_name)
            .map(|c| call_markdown("effect", c)),
        PackKind::Trigger => data
            .triggers
            .iter()
            .find(|c| c.game_name == p.game_name)
            .map(|c| call_markdown("trigger", c)),
        PackKind::Property => data
            .properties
            .iter()
            .find(|x| x.name == p.march_name && p.scope.as_deref().is_none_or(|s| s == x.scope))
            .map(|x| property_markdown(data, x)),
        PackKind::Link => data
            .links
            .iter()
            .find(|l| l.game_name == p.game_name && l.march_name == p.march_name)
            .map(|l| {
                format!(
                    "{}\nScope link · game: `{}`",
                    code(&format!(
                        "{}.{}: {}",
                        l.from_scope, l.march_name, l.to_scope
                    )),
                    l.game_name
                )
            }),
        PackKind::Iterator => data
            .iterators
            .iter()
            .find(|i| i.march_name == p.march_name)
            .map(|i| {
                format!(
                    "{}\ngame: `{}`",
                    code(&format!(
                        "{}.{}: iterator of {}",
                        i.from_scope, i.march_name, i.to_scope
                    )),
                    i.effect_form
                )
            }),
    }
}

/// The header line of a definition.
pub fn def_head(def: &DefInfo) -> String {
    let ty = |t: &Option<Type>| t.as_ref().map(|t| format!(": {t}")).unwrap_or_default();
    let val = |v: &Option<String>| v.as_ref().map(|v| format!(" = {v}")).unwrap_or_default();
    match &def.kind {
        DefKind::Function | DefKind::Method | DefKind::ExtendVar | DefKind::Extern => {
            def.detail.clone()
        }
        DefKind::Class => {
            let params: Vec<String> = def
                .params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect();
            format!("class {}({})", def.name, params.join(", "))
        }
        DefKind::Const => format!("const {}{}{}", def.name, ty(&def.ty), val(&def.value)),
        DefKind::Param => format!("(parameter) {}{}", def.name, ty(&def.ty)),
        DefKind::Local { mutable } => format!(
            "{} {}{}{}",
            if *mutable { "var" } else { "let" },
            def.name,
            ty(&def.ty),
            if *mutable {
                String::new()
            } else {
                val(&def.value)
            }
        ),
        DefKind::Declaration(kw) => match &def.scope {
            Some(s) if !def.name.is_empty() => format!("{kw} {} for {s}", def.name),
            _ if !def.name.is_empty() => format!("{kw} {}", def.name),
            _ => kw.clone(),
        },
        DefKind::Construct => format!("construct {}", def.name),
    }
}

/// Hover text of a definition: header, generated IDs, localisation.
pub fn def_markdown(def: &DefInfo) -> String {
    let mut lines = vec![code(&def_head(def))];
    match def.generated_ids.as_slice() {
        [] => {}
        [one] => lines.push(format!("Generated ID: `{one}`")),
        many => {
            let shown: Vec<String> = many.iter().take(8).map(|i| format!("`{i}`")).collect();
            let more = if many.len() > 8 { ", …" } else { "" };
            lines.push(format!("Generated IDs: {}{more}", shown.join(", ")));
        }
    }
    if !def.loc.is_empty() {
        let loc: Vec<String> = def
            .loc
            .iter()
            .take(6)
            .map(|(k, t)| format!("- `{k}`: {t}"))
            .collect();
        lines.push(format!("Localisation:\n{}", loc.join("\n")));
    }
    lines.join("\n\n")
}
