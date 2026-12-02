//! Quick fixes for diagnostics whose fix is mechanical.

use crate::analysis::{Analysis, Origin};
use crate::nav::{Edits, has_attribute_above, line_start_and_indent};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_syntax::ast::ItemKind;

/// One code action.
pub struct Fix {
    pub title: String,
    /// The diagnostic it fixes.
    pub diag: Diagnostic,
    pub edits: Edits,
    pub preferred: bool,
}

/// Lint names for `@allow(…)` (contract 4 §4).
const LINTS: &[(&str, &str)] = &[
    ("W1101", "neverFired"),
    ("W1102", "neverAvailable"),
    ("W1103", "neverSet"),
    ("W1104", "neverChecked"),
    ("W1105", "missingLoc"),
    ("W1106", "missingIcon"),
];

/// The text between the first pair of backticks after `marker`.
fn quoted_after<'t>(text: &'t str, marker: &str) -> Option<&'t str> {
    let rest = &text[text.find(marker)? + marker.len()..];
    let rest = &rest[rest.find('`')? + 1..];
    Some(&rest[..rest.find('`')?])
}

fn one(file: FileId, span: Span, text: String) -> Edits {
    let mut e = Edits::new();
    e.insert(file, vec![(span, text)]);
    e
}

impl Analysis {
    /// Fixes for the diagnostics of `id` that touch `[start, end]`.
    pub fn code_actions(&mut self, id: FileId, start: u32, end: u32) -> Vec<Fix> {
        let diags: Vec<Diagnostic> = self
            .diagnostics(id)
            .into_iter()
            .filter(|d| {
                let s = d.primary.span;
                s.file == id && s.start <= end && start <= s.end
            })
            .collect();
        let mut out = Vec::new();
        for d in diags {
            self.fixes_for(id, &d, &mut out);
        }
        out
    }

    fn fixes_for(&mut self, id: FileId, d: &Diagnostic, out: &mut Vec<Fix>) {
        let span = d.primary.span;
        let help = d.help.clone().unwrap_or_default();
        let fix = |title: String, edits: Edits, preferred: bool| Fix {
            title,
            diag: d.clone(),
            edits,
            preferred,
        };
        // `did you mean `5%`?`, `did you mean `addPoliticalPower`?`
        if let Some(x) = quoted_after(&help, "did you mean") {
            out.push(fix(
                format!("Replace with `{x}`"),
                one(id, span, x.to_owned()),
                true,
            ));
        }
        // Paradox operators: `AND` → `&&`.
        for (word, op) in [("AND", "&&"), ("OR", "||"), ("NOT", "!")] {
            if !help.contains(&format!("Paradox's `{word}`")) {
                continue;
            }
            if let Some(at) = self.word_from(id, span.start, word) {
                let edit = if word == "NOT" { "!" } else { op };
                out.push(fix(
                    format!("Replace `{word}` with `{op}`"),
                    one(id, at, edit.to_owned()),
                    true,
                ));
            }
        }
        // Lints: `@allow(name)` on the enclosing declaration.
        if let Some((_, lint)) = LINTS.iter().find(|(c, _)| *c == d.code) {
            let at = self.attribute_anchor(id, span.start);
            let (line, indent) = line_start_and_indent(&self.doc(id).text, at);
            out.push(fix(
                format!("Add `@allow({lint})`"),
                one(
                    id,
                    Span::new(id, line, line),
                    format!("{indent}@allow({lint})\n"),
                ),
                false,
            ));
        }
        // Unknown names: import a public item of another module.
        if d.code == "E0201"
            && let Some(name) = quoted_after(&d.message, "unknown name")
                .or_else(|| quoted_after(&d.message, "unknown function"))
                // A game-object list that also takes the mod's own
                // declarations (`spirits += [Recovery]`).
                .or_else(|| quoted_after(&d.message, "the game has no"))
        {
            let name = name.to_owned();
            for module in self.modules_exporting(id, &name) {
                let at = self.import_anchor(id);
                out.push(fix(
                    format!("Add `import {module}.{{{name}}}`"),
                    one(
                        id,
                        Span::new(id, at, at),
                        format!("import {module}.{{{name}}}\n"),
                    ),
                    true,
                ));
            }
        }
        // W1130: keep the old generated ID.
        if d.code == "W1130"
            && let (Some(old), Some(new)) = (
                quoted_after(&d.message, " "),
                quoted_after(&d.message, "renamed to"),
            )
        {
            self.renamed_fix(id, d, old.to_owned(), new.to_owned(), out);
        }
    }

    /// `@renamedFrom(Old)` (or `@id(…)`) on the declaration a W1130 is at.
    fn renamed_fix(
        &mut self,
        id: FileId,
        d: &Diagnostic,
        old: String,
        new: String,
        out: &mut Vec<Fix>,
    ) {
        let span = d.primary.span;
        let name = self.table(id).and_then(|t| {
            t.defs
                .iter()
                .find(|x| x.full_span == Some(span) || x.generated_ids.contains(&new))
                .map(|x| x.name.clone())
        });
        let attr = match name {
            Some(n) if !n.is_empty() && new.ends_with(&n) => {
                let prefix = &new[..new.len() - n.len()];
                match old.strip_prefix(prefix) {
                    Some(o) if crate::nav::is_ident(o) => format!("@renamedFrom({o})"),
                    _ => format!("@id(\"{old}\")"),
                }
            }
            _ => match old.rsplit_once('.') {
                Some((_, n)) if n.parse::<u32>().is_ok() => format!("@id({n})"),
                _ => format!("@id(\"{old}\")"),
            },
        };
        let text = &self.doc(id).text;
        if has_attribute_above(text, span.start, "renamedFrom") {
            return;
        }
        let (line, indent) = line_start_and_indent(text, span.start);
        out.push(Fix {
            title: format!("Add `{attr}` (keep save compatibility)"),
            diag: d.clone(),
            edits: one(id, Span::new(id, line, line), format!("{indent}{attr}\n")),
            preferred: true,
        });
    }

    /// The first whole-word `word` at or after `from` on the same line.
    fn word_from(&self, id: FileId, from: u32, word: &str) -> Option<Span> {
        let text = &self.doc(id).text;
        let (line, _) = line_start_and_indent(text, from);
        let line_end = text[line as usize..]
            .find('\n')
            .map_or(text.len(), |i| line as usize + i);
        let hay = &text[line as usize..line_end];
        let is_word = |b: Option<u8>| b.is_none_or(|b| !(b.is_ascii_alphanumeric() || b == b'_'));
        hay.match_indices(word)
            .map(|(i, _)| line as usize + i)
            .find(|&i| {
                i + word.len() > from as usize
                    && is_word(i.checked_sub(1).map(|j| text.as_bytes()[j]))
                    && is_word(text.as_bytes().get(i + word.len()).copied())
            })
            .map(|i| Span::new(id, i as u32, (i + word.len()) as u32))
    }

    /// Where an attribute for the thing at `offset` goes: the start of the
    /// innermost declaration or item containing it.
    fn attribute_anchor(&self, id: FileId, offset: u32) -> u32 {
        let doc = self.doc(id);
        let mut best = None;
        crate::walk::visit_decls(&doc.ast, &mut |d| {
            if d.span.start <= offset && offset < d.span.end {
                best = Some(d.span.start);
            }
        });
        best.or_else(|| {
            doc.ast
                .items
                .iter()
                .find(|i| i.span.start <= offset && offset < i.span.end)
                .map(|i| i.span.start)
        })
        .unwrap_or(offset)
    }

    /// After the last `import` at the top of the file, else its start.
    fn import_anchor(&self, id: FileId) -> u32 {
        let doc = self.doc(id);
        let last = doc
            .ast
            .items
            .iter()
            .take_while(|i| matches!(i.kind, ItemKind::Import(_) | ItemKind::DocComment(_)))
            .filter(|i| matches!(i.kind, ItemKind::Import(_)))
            .last();
        match last {
            Some(i) => {
                let rest = &doc.text[i.span.end as usize..];
                i.span.end + rest.find('\n').map_or(rest.len(), |n| n + 1) as u32
            }
            None => 0,
        }
    }

    /// Modules (`events.belgium`) of `id`'s project, other than its own,
    /// with a public top-level item `name`.
    fn modules_exporting(&mut self, id: FileId, name: &str) -> Vec<String> {
        let Origin::Project(root) = self.doc(id).origin.clone() else {
            return Vec::new();
        };
        let src = root.join("src");
        let mut out = Vec::new();
        for f in self.group_of(id) {
            let doc = self.doc(f);
            if f == id || doc.origin != Origin::Project(root.clone()) {
                continue;
            }
            let Ok(rel) = doc.path.strip_prefix(&src) else {
                continue;
            };
            let exported = doc.ast.items.iter().any(|i| {
                i.public
                    && match &i.kind {
                        ItemKind::Function(f) => f.name.text == name,
                        ItemKind::Const(c) => c.name.text == name,
                        ItemKind::Class(c) => c.name.text == name,
                        ItemKind::Extern(x) => x.name.text == name,
                        ItemKind::Declaration(g) => matches!(
                            &g.name,
                            Some(march_syntax::ast::DeclName::Ident(i)) if i.text == name
                        ),
                        _ => false,
                    }
            });
            if exported {
                let rel: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                let rel = rel.join("/");
                let rel = rel.strip_suffix(".march").unwrap_or(&rel);
                out.push(rel.replace('/', "."));
            }
        }
        out
    }
}
