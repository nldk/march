//! Hover: what a name means, from the pack's data and constructs, the
//! attribute table and the project's own declarations.

use crate::pack::{ATTRIBUTES, PackInfo, call_markdown, property_markdown};
use march_diagnostics::FileId;
use march_gamepack::{GameData, GameObject};
use march_syntax::lexer::{TokenKind, lex};

/// An identifier or keyword token under the cursor.
pub struct Word {
    pub start: u32,
    pub end: u32,
    pub text: String,
    /// Written directly after `@`.
    pub attribute: bool,
    /// Written after `extend` (`extend technology …`): a construct keyword
    /// here means its `form extend` schema.
    pub after_extend: bool,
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
    let after_extend = tokens[..i]
        .iter()
        .rev()
        .find(|t| !t.kind.is_trivia())
        .is_some_and(|t| matches!(&t.kind, TokenKind::Kw(k) if k.as_str() == "extend"));
    Some(Word {
        start: t.span.start,
        end: t.span.end,
        text,
        attribute,
        after_extend,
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
    if word.after_extend
        && let Some(c) = pack.extend_construct(name)
    {
        return Some(c.markdown());
    }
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

/// A game object written in call form under the cursor: `Province(516)`,
/// `State(6)`. The scope name, the id and the range of the whole literal.
pub struct ObjectLiteral {
    pub kind: String,
    pub id: String,
    pub start: u32,
    pub end: u32,
}

/// The `Name(<int>)` literal containing `offset`, if any (any name: the
/// caller checks it is a pack scope).
pub fn object_literal_at(text: &str, offset: u32) -> Option<ObjectLiteral> {
    let (tokens, _) = lex(FileId(0), text);
    tokens.windows(4).find_map(|w| {
        let (TokenKind::Ident(kind), TokenKind::LParen, TokenKind::Int(id), TokenKind::RParen) =
            (&w[0].kind, &w[1].kind, &w[2].kind, &w[3].kind)
        else {
            return None;
        };
        (w[0].span.start <= offset && offset <= w[3].span.end).then(|| ObjectLiteral {
            kind: kind.clone(),
            id: id.to_string(),
            start: w[0].span.start,
            end: w[3].span.end,
        })
    })
}

/// The pack's scopes whose objects are written in call form (`State(6)`,
/// not a bare tag) and that the game data lists.
pub fn call_form_scopes<'a>(
    pack: &'a PackInfo,
    game: &'a GameData,
) -> impl Iterator<Item = &'a str> + 'a {
    pack.data()
        .scopes
        .iter()
        .filter(move |s| !s.bare_literal && game.objects.contains_key(&s.name))
        .map(|s| s.name.as_str())
}

fn object<'a>(game: &'a GameData, kind: &str, id: &str) -> Option<&'a GameObject> {
    game.objects.get(kind)?.iter().find(|o| o.id == id)
}

/// The object's display name, when the data has one besides its id.
fn display_name(o: &GameObject) -> Option<&str> {
    (!o.name.is_empty() && o.name != o.id).then_some(o.name.as_str())
}

/// One line about a game object for completion: its name, the state it is
/// in, its owner, terrain and category, as far as the data has them
/// (`Antwerpen · Flanders (6) · urban`).
pub fn object_detail(game: &GameData, o: &GameObject) -> String {
    let mut parts: Vec<String> = display_name(o).map(str::to_owned).into_iter().collect();
    if let Some(s) = o.props.get("state") {
        parts.push(match object(game, "State", s).and_then(display_name) {
            Some(name) => format!("{name} ({s})"),
            None => format!("State {s}"),
        });
    }
    if let Some(owner) = o.props.get("owner") {
        parts.push(owner.clone());
    }
    for key in ["terrain", "category"] {
        if let Some(v) = o.props.get(key) {
            parts.push(v.replace('_', " "));
        }
    }
    parts.join(" · ")
}

/// Markdown for game object `kind` `id`: its name and, as far as the data
/// has them, its state, owner (with the owner's name; a province's is its
/// state's), terrain, category and whether it is coastal.
pub fn object_markdown(game: &GameData, kind: &str, id: &str) -> Option<String> {
    let o = object(game, kind, id)?;
    let mut s = format!("```march\n{kind}({id})\n```\n");
    if let Some(name) = display_name(o) {
        s.push_str(&format!("**{name}**\n"));
    }
    let mut lines = Vec::new();
    let state = o
        .props
        .get("state")
        .and_then(|st| object(game, "State", st));
    if let Some(st) = state {
        lines.push(match display_name(st) {
            Some(name) => format!("State: {name} (`State({})`)", st.id),
            None => format!("State: `State({})`", st.id),
        });
    }
    let owner = o
        .props
        .get("owner")
        .or_else(|| state.and_then(|st| st.props.get("owner")));
    if let Some(tag) = owner {
        lines.push(match object(game, "Country", tag).and_then(display_name) {
            Some(name) => format!("Owner: {name} (`{tag}`)"),
            None => format!("Owner: `{tag}`"),
        });
    }
    for (key, label) in [("terrain", "Terrain"), ("category", "Category")] {
        if let Some(v) = o.props.get(key) {
            lines.push(format!("{label}: {}", v.replace('_', " ")));
        }
    }
    if o.props.get("coastal").is_some_and(|c| c == "yes") {
        lines.push("Coastal".into());
    }
    if !lines.is_empty() {
        s.push('\n');
        s.push_str(&lines.join("  \n"));
    }
    Some(s)
}
