//! Hover: what a name means, from the pack's data and constructs, the
//! attribute table and the project's own declarations.

use crate::pack::{ATTRIBUTES, PackInfo, call_markdown, property_markdown};
use march_diagnostics::FileId;
use march_syntax::lexer::{TokenKind, lex};

/// An identifier or keyword token under the cursor.
pub struct Word {
    pub start: u32,
    pub end: u32,
    pub text: String,
    /// Written directly after `@`.
    pub attribute: bool,
}

/// The identifier/keyword token containing `offset` (or ending at it).
pub fn word_at(text: &str, offset: u32) -> Option<Word> {
    let (tokens, _) = lex(FileId(0), text);
    let i = tokens.iter().position(|t| {
        matches!(t.kind, TokenKind::Ident(_) | TokenKind::Kw(_))
            && t.span.start <= offset
            && offset <= t.span.end
    })?;
    let t = &tokens[i];
    let text = match &t.kind {
        TokenKind::Ident(s) => s.clone(),
        TokenKind::Kw(k) => k.as_str().to_owned(),
        _ => unreachable!(),
    };
    let attribute =
        i > 0 && tokens[i - 1].kind == TokenKind::At && tokens[i - 1].span.end == t.span.start;
    Some(Word {
        start: t.span.start,
        end: t.span.end,
        text,
        attribute,
    })
}

/// Markdown describing `word`, from the pack and the attribute table.
pub fn describe(word: &Word, pack: Option<&PackInfo>) -> Option<String> {
    if word.attribute {
        let (_, sig, desc) = ATTRIBUTES.iter().find(|(n, _, _)| *n == word.text)?;
        return Some(format!("```march\n{sig}\n```\n{desc}"));
    }
    let pack = pack?;
    let name = word.text.as_str();
    if let Some(c) = pack.construct(name) {
        return Some(c.markdown());
    }
    let data = pack.data();
    let props: Vec<String> = data
        .properties
        .iter()
        .filter(|p| p.name == name)
        .map(|p| property_markdown(data, p))
        .collect();
    if !props.is_empty() {
        return Some(props.join("\n\n---\n\n"));
    }
    if let Some(e) = data.effects.iter().find(|e| e.march_name == name) {
        return Some(call_markdown("effect", e));
    }
    if let Some(t) = data.triggers.iter().find(|t| t.march_name == name) {
        return Some(call_markdown("trigger", t));
    }
    if let Some(l) = data.links.iter().find(|l| l.march_name == name) {
        return Some(format!(
            "```march\n{}.{}: {}\n```\nScope link · game: `{}`",
            l.from_scope, l.march_name, l.to_scope, l.game_name
        ));
    }
    if let Some(i) = data.iterators.iter().find(|i| i.march_name == name) {
        return Some(format!(
            "```march\n{}.{}: iterator of {}\n```\ngame: `{}`",
            i.from_scope, i.march_name, i.to_scope, i.effect_form
        ));
    }
    if let Some(s) = data.scopes.iter().find(|s| s.name == name) {
        return Some(format!(
            "```march\nscope type {}\n```\ngame: `{}`",
            s.name, s.game_name
        ));
    }
    if let Some(e) = data.enums.iter().find(|e| e.name == name) {
        let values: Vec<&str> = e.values.iter().map(|(m, _)| m.as_str()).collect();
        return Some(format!(
            "```march\nenum {}\n```\n{}",
            e.name,
            values.join(", ")
        ));
    }
    for e in &data.enums {
        if let Some((m, g)) = e.values.iter().find(|(m, _)| m == name) {
            return Some(format!("```march\n{}.{m}\n```\ngame: `{g}`", e.name));
        }
    }
    None
}
