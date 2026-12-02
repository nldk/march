//! Map literals in MARCH code (Studio part 2): `State(6)`, `Province(1234)`
//! and country tags (`BEL`), found with the real lexer (never inside strings,
//! comments or `paradox { }` blocks), with the game's names for hover cards
//! and name comments, and the exact text edits a map pick writes.
//!
//! Value format: `State(6)`, `Province(1234)`, bare tags; the name comment
//! is `// Flanders` when the value ends its line, else `/* Flanders */`.

use crate::pick::{self, PickedItem};
use crate::{PickKind, PickRequest, Picked};
use march_diagnostics::FileId;
use march_edit::EditOp;
use march_gamepack::GameData;
use march_syntax::lexer::{Token, TokenKind, lex, lex_range};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MapLitKind {
    State,
    Province,
    Country,
}

/// One literal: its kind, game id (`6`, `BEL`) and byte range in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapLiteral {
    pub kind: MapLitKind,
    pub id: String,
    pub range: Range<usize>,
}

impl MapLiteral {
    pub fn pick_kind(&self) -> PickKind {
        match self.kind {
            MapLitKind::State => PickKind::State,
            MapLitKind::Province => PickKind::Province,
            MapLitKind::Country => PickKind::Country,
        }
    }

    /// The literal as the picker's current value.
    pub fn picked(&self) -> Option<Picked> {
        Some(match self.kind {
            MapLitKind::State => Picked::State(self.id.parse().ok()?),
            MapLitKind::Province => Picked::Province(self.id.parse().ok()?),
            MapLitKind::Country => Picked::Country(self.id.clone()),
        })
    }
}

/// Decides which identifiers are country tags.
///
/// Best: the latest check's resolution of each identifier (when it saw the
/// current text). Then the game's tag list. Last: the shape of a tag
/// (`[A-Z][A-Z0-9]{2}`) outside calls, member accesses and named arguments.
#[derive(Debug, Clone, Default)]
pub struct TagOracle {
    /// Identifier ranges the checker resolved → whether to a country.
    resolved: Option<HashMap<(usize, usize), bool>>,
    tags: Option<HashSet<String>>,
}

impl TagOracle {
    /// Only the shape of a tag.
    pub fn heuristic() -> Self {
        TagOracle::default()
    }

    /// The game's tags (`GameData` objects of kind `Country`).
    pub fn with_game(mut self, game: Option<&GameData>) -> Self {
        if let Some(list) = game.and_then(|g| g.objects.get("Country"))
            && !list.is_empty()
        {
            self.tags = Some(list.iter().map(|o| o.id.clone()).collect());
        }
        self
    }

    /// What the checker resolved in `file` (its display path, as in
    /// `CheckOutput::files`), for a text starting at byte `base` of the
    /// file and `len` bytes long. Ranges are relative to that text.
    pub fn with_check(
        mut self,
        out: &march_sema::CheckOutput,
        file: &Path,
        base: usize,
        len: usize,
    ) -> Self {
        let display = file.to_string_lossy().replace('\\', "/");
        let Some(id) = out
            .files
            .iter()
            .find(|(_, f)| **f == display)
            .map(|(id, _)| *id)
        else {
            return self;
        };
        let mut map = HashMap::new();
        for (span, target) in &out.symbols.refs {
            let (s, e) = (span.start as usize, span.end as usize);
            if span.file != id || s < base || e > base + len {
                continue;
            }
            let country = matches!(
                target,
                march_sema::symbols::Target::GameObject { kind, .. } if kind == "Country"
            );
            map.insert((s - base, e - base), country);
        }
        self.resolved = Some(map);
        self
    }

    fn is_tag(
        &self,
        ident: &str,
        range: (usize, usize),
        prev: Option<&Token>,
        next: Option<&Token>,
    ) -> bool {
        if let Some(r) = &self.resolved
            && let Some(country) = r.get(&range)
        {
            return *country;
        }
        let b = ident.as_bytes();
        let shape = b.len() == 3
            && b[0].is_ascii_uppercase()
            && b[1..]
                .iter()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if !shape {
            return false;
        }
        let after_dot = prev.is_some_and(|t| t.kind == TokenKind::Dot);
        let called = next.is_some_and(|t| matches!(t.kind, TokenKind::LParen | TokenKind::Colon));
        if after_dot || called {
            return false;
        }
        self.tags.as_ref().is_none_or(|t| t.contains(ident))
    }
}

/// Every map literal in `text`, in order.
pub fn find_literals(text: &str, tags: &TagOracle) -> Vec<MapLiteral> {
    let (tokens, _) = lex(FileId(0), text);
    let toks: Vec<&Token> = tokens.iter().filter(|t| !t.kind.is_trivia()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i];
        if let TokenKind::Ident(name) = &t.kind {
            let prev = i.checked_sub(1).map(|p| toks[p]);
            let kind = match name.as_str() {
                "State" => Some(MapLitKind::State),
                "Province" => Some(MapLitKind::Province),
                _ => None,
            };
            if let Some(kind) = kind
                && prev.is_none_or(|p| p.kind != TokenKind::Dot)
                && let [open, num, close] = toks.get(i + 1..i + 4).unwrap_or_default()
                && open.kind == TokenKind::LParen
                && close.kind == TokenKind::RParen
                && let TokenKind::Int(n) = num.kind
                && n >= 0
            {
                out.push(MapLiteral {
                    kind,
                    id: n.to_string(),
                    range: t.span.start as usize..close.span.end as usize,
                });
                i += 4;
                continue;
            }
            let range = (t.span.start as usize, t.span.end as usize);
            if tags.is_tag(name, range, prev, toks.get(i + 1).copied()) {
                out.push(MapLiteral {
                    kind: MapLitKind::Country,
                    id: name.clone(),
                    range: range.0..range.1,
                });
            }
        }
        i += 1;
    }
    out
}

/// Names of states, provinces and countries from the game data.
#[derive(Debug, Default)]
pub struct Names {
    states: HashMap<u32, (String, Option<String>)>,
    provinces: HashMap<u32, (String, Option<u32>)>,
    countries: HashMap<String, String>,
}

impl Names {
    pub fn from_game(game: &GameData) -> Self {
        let list = |k: &str| game.objects.get(k).map(Vec::as_slice).unwrap_or_default();
        let mut n = Names::default();
        for s in list("State") {
            if let Ok(id) = s.id.parse() {
                n.states
                    .insert(id, (s.name.clone(), s.props.get("owner").cloned()));
            }
        }
        for p in list("Province") {
            if let Ok(id) = p.id.parse() {
                let state = p.props.get("state").and_then(|s| s.parse().ok());
                n.provinces.insert(id, (p.name.clone(), state));
            }
        }
        for c in list("Country") {
            n.countries.insert(c.id.clone(), c.name.clone());
        }
        n
    }

    /// Names for `game`, built once per game data (shared across frames).
    pub fn cached(game: Option<&Arc<GameData>>) -> Arc<Names> {
        type Memo = Option<(Arc<GameData>, Arc<Names>)>;
        static MEMO: Mutex<Memo> = Mutex::new(None);
        let Some(game) = game else {
            return Arc::new(Names::default());
        };
        let mut memo = MEMO.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((g, n)) = memo.as_ref()
            && Arc::ptr_eq(g, game)
        {
            return n.clone();
        }
        let names = Arc::new(Names::from_game(game));
        *memo = Some((game.clone(), names.clone()));
        names
    }

    pub fn state(&self, id: u32) -> Option<&str> {
        self.states.get(&id).map(|s| s.0.as_str())
    }

    pub fn owner(&self, state: u32) -> Option<&str> {
        self.states.get(&state).and_then(|s| s.1.as_deref())
    }

    /// The province's own name (victory point) when it has one.
    pub fn province(&self, id: u32) -> Option<&str> {
        let (name, _) = self.provinces.get(&id)?;
        (*name != id.to_string()).then_some(name.as_str())
    }

    pub fn state_of(&self, province: u32) -> Option<u32> {
        self.provinces.get(&province).and_then(|p| p.1)
    }

    pub fn country(&self, tag: &str) -> Option<&str> {
        self.countries.get(tag).map(String::as_str)
    }

    /// The hover line: `State 6 · Flanders, owner BEL`.
    pub fn hover_text(&self, lit: &MapLiteral) -> String {
        let id = lit.id.as_str();
        match lit.kind {
            MapLitKind::State => {
                let Some(n) = id.parse().ok().and_then(|n| self.state(n).map(|s| (n, s))) else {
                    return format!("State {id}");
                };
                match self.owner(n.0) {
                    Some(o) => format!("State {id} \u{b7} {}, owner {o}", n.1),
                    None => format!("State {id} \u{b7} {}", n.1),
                }
            }
            MapLitKind::Province => {
                let Ok(p) = id.parse::<u32>() else {
                    return format!("Province {id}");
                };
                let own = self.province(p);
                let state = self
                    .state_of(p)
                    .and_then(|s| self.state(s).map(|n| format!("State {s} \u{b7} {n}")));
                match (own, state) {
                    (Some(o), Some(s)) => format!("Province {id} \u{b7} {o} ({s})"),
                    (Some(o), None) => format!("Province {id} \u{b7} {o}"),
                    (None, Some(s)) => format!("Province {id} \u{b7} {s}"),
                    (None, None) => format!("Province {id}"),
                }
            }
            MapLitKind::Country => match self.country(id) {
                Some(n) => format!("{id} \u{b7} {n}"),
                None => id.to_owned(),
            },
        }
    }

    /// Whether the game data knows anything (no install: empty).
    pub fn is_empty(&self) -> bool {
        self.states.is_empty() && self.countries.is_empty()
    }
}

fn line_end(text: &str, from: usize) -> usize {
    let end = text[from..].find('\n').map_or(text.len(), |i| from + i);
    if end > from && text.as_bytes()[end - 1] == b'\r' {
        end - 1
    } else {
        end
    }
}

/// A name comment belonging to the value ending at `at`.
struct OwnComment {
    /// Where the spaces before the comment start.
    ws: usize,
    start: usize,
    end: usize,
    /// A `//` comment.
    line: bool,
}

/// The value's name comment: directly after it, or (`//`) ending the line
/// and naming the old value (`old_name`).
fn own_comment(text: &str, at: usize, old_name: Option<&str>) -> Option<OwnComment> {
    let eol = line_end(text, at);
    let (tokens, _) = lex_range(FileId(0), text, at, eol);
    let mut code_between = false;
    for t in &tokens {
        let (s, e) = (t.span.start as usize, t.span.end as usize);
        let ws = text[..s].trim_end_matches([' ', '\t']).len().max(at);
        match t.kind {
            TokenKind::BlockComment if !code_between && !text[s..e].contains('\n') => {
                return Some(OwnComment {
                    ws,
                    start: s,
                    end: e,
                    line: false,
                });
            }
            TokenKind::LineComment | TokenKind::DocComment(_) => {
                if !code_between {
                    return Some(OwnComment {
                        ws,
                        start: s,
                        end: e,
                        line: true,
                    });
                }
                // A comment at the end of the line naming the old value.
                let body = text[s..e].trim_start_matches('/').trim();
                let named = old_name.is_some_and(|n| {
                    body.strip_prefix(n)
                        .is_some_and(|r| r.chars().next().is_none_or(|c| !c.is_alphanumeric()))
                });
                return named.then_some(OwnComment {
                    ws,
                    start: s,
                    end: e,
                    line: true,
                });
            }
            TokenKind::Eof => break,
            _ => code_between = true,
        }
    }
    None
}

/// Whether only spaces (or nothing) follow `at` on its line.
pub fn ends_line(text: &str, at: usize) -> bool {
    text[at..line_end(text, at)].trim().is_empty()
}

fn item_of(lit: &MapLiteral) -> Option<PickedItem> {
    Some(match lit.kind {
        MapLitKind::State => PickedItem::State(lit.id.parse().ok()?),
        MapLitKind::Province => PickedItem::Province(lit.id.parse().ok()?),
        MapLitKind::Country => PickedItem::Country(lit.id.clone()),
    })
}

/// Replaces the value at `range` of `text` (a document at `file`) by the
/// pick, with its name comment ([`Picked::to_march`]: call inside the
/// picker's `on_pick`, where names are known). The value's own name
/// comment, if any (directly after it, or ending the line and naming the
/// old value), is replaced; every other byte stays as it was.
pub fn replace_value(file: &Path, text: &str, range: Range<usize>, picked: &Picked) -> EditOp {
    let old = find_literals(&text[range.clone()], &TagOracle::heuristic());
    let old_name = match old.as_slice() {
        [one] if one.range == (0..range.len()) => item_of(one).and_then(|i| pick::name_of(&i)),
        _ => None,
    };
    let (end, new) = match own_comment(text, range.end, old_name.as_deref()) {
        // A list carries its names inside: the old comment goes.
        Some(c) if picked.is_list() => {
            let kept = &text[range.end..c.ws];
            (c.end, format!("{}{kept}", picked.to_march(false)))
        }
        Some(c) => {
            // `to_march` writes `value // name`: the new comment goes
            // where the old one was, with the same spacing.
            let plain = picked.to_march_plain();
            let full = picked.to_march(c.line || ends_line(text, c.end));
            let comment = full[plain.len()..].trim_start();
            let kept = &text[range.end..c.ws];
            let gap = match (comment.is_empty(), &text[c.ws..c.start]) {
                (true, _) => "",
                (false, "") => " ",
                (false, g) => g,
            };
            (c.end, format!("{plain}{kept}{gap}{comment}"))
        }
        None => (range.end, picked.to_march(ends_line(text, range.end))),
    };
    EditOp::ReplaceText {
        file: file.to_owned(),
        start: range.start as u32,
        end: end as u32,
        text: new,
    }
}

/// Inserts the pick (with its name comment) at byte `at` of `text`.
pub fn insert_value(file: &Path, text: &str, at: usize, picked: &Picked) -> EditOp {
    EditOp::ReplaceText {
        file: file.to_owned(),
        start: at as u32,
        end: at as u32,
        text: picked.to_march(ends_line(text, at)),
    }
}

/// Moves a `ReplaceText` computed over a piece of a file (starting at byte
/// `base` of the file) to file offsets.
fn shifted(op: EditOp, base: usize) -> EditOp {
    match op {
        EditOp::ReplaceText {
            file,
            start,
            end,
            text,
        } => EditOp::ReplaceText {
            file,
            start: start + base as u32,
            end: end + base as u32,
            text,
        },
        other => other,
    }
}

/// The current value of a field of `kind` written as `src` (`State(6)`,
/// `BEL`, `[State(6), State(7)]`), for preselecting it in the picker.
/// `None` for anything else (an expression, a variable).
pub fn parse_value(src: &str, kind: PickKind) -> Option<Picked> {
    let src = src.trim();
    let lits = find_literals(src, &TagOracle::heuristic());
    let of = |k: MapLitKind| lits.iter().filter(move |l| l.kind == k);
    let single = |k: MapLitKind| match lits.as_slice() {
        [l] if l.kind == k && l.range == (0..src.len()) => l.picked(),
        _ => None,
    };
    let list = src.starts_with('[') && src.ends_with(']');
    match kind {
        PickKind::State => single(MapLitKind::State),
        PickKind::Province => single(MapLitKind::Province),
        PickKind::Country => single(MapLitKind::Country),
        PickKind::States if list => Some(Picked::States(
            of(MapLitKind::State)
                .filter_map(|l| l.id.parse().ok())
                .collect(),
        )),
        PickKind::Provinces if list => Some(Picked::Provinces(
            of(MapLitKind::Province)
                .filter_map(|l| l.id.parse().ok())
                .collect(),
        )),
        PickKind::Countries if list => Some(Picked::Countries(
            of(MapLitKind::Country).map(|l| l.id.clone()).collect(),
        )),
        _ => None,
    }
}

/// The picker request re-picking `lit` of `text`, a piece of `file`
/// starting at byte `base` (0 for the whole document).
pub fn repick_request(file: &Path, text: &str, base: usize, lit: &MapLiteral) -> PickRequest {
    let (file, text, range) = (file.to_owned(), text.to_owned(), lit.range.clone());
    PickRequest {
        kind: lit.pick_kind(),
        current: lit.picked(),
        constraint: None,
        on_pick: Box::new(move |p| vec![shifted(replace_value(&file, &text, range, p), base)]),
    }
}

/// The picker request inserting a value of `kind` at byte `at` of `text`
/// (a piece of `file` starting at byte `base`).
pub fn insert_request(
    file: &Path,
    text: &str,
    base: usize,
    at: usize,
    kind: PickKind,
) -> PickRequest {
    let (file, text) = (file.to_owned(), text.to_owned());
    PickRequest {
        kind,
        current: None,
        constraint: None,
        on_pick: Box::new(move |p| vec![shifted(insert_value(&file, &text, at, p), base)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PickNames;
    use march_gamepack::GameObject;
    use std::collections::BTreeMap;

    fn obj(id: &str, name: &str, props: &[(&str, &str)]) -> GameObject {
        GameObject {
            id: id.into(),
            name: name.into(),
            props: props
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    fn game() -> GameData {
        let mut objects = BTreeMap::new();
        objects.insert(
            "State".into(),
            vec![
                obj("6", "Flanders", &[("owner", "BEL")]),
                obj("34", "Wallonia", &[("owner", "BEL")]),
            ],
        );
        objects.insert(
            "Province".into(),
            vec![
                obj("6446", "Brussels", &[("state", "6")]),
                obj("1234", "1234", &[("state", "34")]),
            ],
        );
        objects.insert(
            "Country".into(),
            vec![obj("BEL", "Belgium", &[]), obj("FRA", "France", &[])],
        );
        GameData {
            version: None,
            objects,
        }
    }

    fn apply(text: &str, op: &EditOp) -> String {
        let EditOp::ReplaceText {
            start,
            end,
            text: t,
            ..
        } = op
        else {
            panic!("{op:?}")
        };
        format!("{}{t}{}", &text[..*start as usize], &text[*end as usize..])
    }

    fn ids(text: &str, tags: &TagOracle) -> Vec<(MapLitKind, String, String)> {
        find_literals(text, tags)
            .into_iter()
            .map(|l| (l.kind, l.id, text[l.range].to_owned()))
            .collect()
    }

    #[test]
    fn finds_states_provinces_and_tags() {
        let text = "event E for Country BEL {\n    State(6).cores += FRA\n    build(Province( 1234 ))\n}\n";
        let found = ids(text, &TagOracle::heuristic());
        assert_eq!(
            found,
            vec![
                (MapLitKind::Country, "BEL".into(), "BEL".into()),
                (MapLitKind::State, "6".into(), "State(6)".into()),
                (MapLitKind::Country, "FRA".into(), "FRA".into()),
                (
                    MapLitKind::Province,
                    "1234".into(),
                    "Province( 1234 )".into()
                ),
            ]
        );
    }

    #[test]
    fn strings_comments_and_raw_blocks_are_ignored() {
        let text = "// State(6) BEL\n/* FRA State(7) */\nlet s = \"State(8) GER\"\nparadox { owner = ITA State(9) }\nState(10)\n";
        let found = ids(text, &TagOracle::heuristic());
        assert_eq!(
            found,
            vec![(MapLitKind::State, "10".into(), "State(10)".into())]
        );
    }

    #[test]
    fn heuristic_skips_calls_members_and_args() {
        let text = "ABC(1)\nx.BEL\nf(TAG: 1)\nfoo(GER)\nBelgium\nB12\n";
        let found: Vec<String> = ids(text, &TagOracle::heuristic())
            .into_iter()
            .map(|f| f.1)
            .collect();
        assert_eq!(found, vec!["GER", "B12"]);
        // With the game's tag list only real tags count.
        let g = game();
        let found: Vec<String> = ids("GER BEL DEF", &TagOracle::heuristic().with_game(Some(&g)))
            .into_iter()
            .map(|f| f.1)
            .collect();
        assert_eq!(found, vec!["BEL"]);
    }

    #[test]
    fn tag_detection_uses_symbols() {
        // `DEF` resolved to a constant, `BEL` to a country, `XYZ` (not
        // resolved, e.g. dead code) falls back to the shape.
        let mut resolved = HashMap::new();
        resolved.insert((0, 3), false);
        resolved.insert((4, 7), true);
        let oracle = TagOracle {
            resolved: Some(resolved),
            tags: None,
        };
        let found: Vec<String> = ids("DEF BEL XYZ", &oracle)
            .into_iter()
            .map(|f| f.1)
            .collect();
        assert_eq!(found, vec!["BEL", "XYZ"]);
    }

    fn pick_names() -> PickNames {
        let mut n = PickNames::default();
        n.states.insert(6, "Flanders".into());
        n.states.insert(34, "Wallonia".into());
        n.provinces.insert(1234, "Wallonia, province 1234".into());
        n.countries.insert("BEL".into(), "Belgium".into());
        n.countries.insert("FRA".into(), "France".into());
        n
    }

    /// `replace_value` as the picker runs it (names known).
    fn rep(text: &str, range: Range<usize>, p: &Picked) -> EditOp {
        pick::with_names(&pick_names(), || {
            replace_value(Path::new("a.march"), text, range, p)
        })
    }

    #[test]
    fn offsets_are_bytes_with_unicode() {
        let text = "// é✓\nlet x = \"Brüssel\" State(6)\n";
        let lits = find_literals(text, &TagOracle::heuristic());
        assert_eq!(&text[lits[0].range.clone()], "State(6)");
        let op = rep(text, lits[0].range.clone(), &Picked::State(34));
        assert_eq!(
            apply(text, &op),
            "// é✓\nlet x = \"Brüssel\" State(34) // Wallonia\n"
        );
    }

    #[test]
    fn comment_style_depends_on_rest_of_line() {
        let text = "fortify(State(34), Brussels)\nx = State(34)\n";
        let lits = find_literals(text, &TagOracle::heuristic());
        let a = rep(text, lits[0].range.clone(), &Picked::State(6));
        assert_eq!(
            apply(text, &a),
            "fortify(State(6) /* Flanders */, Brussels)\nx = State(34)\n"
        );
        let b = rep(text, lits[1].range.clone(), &Picked::State(6));
        assert_eq!(
            apply(text, &b),
            "fortify(State(34), Brussels)\nx = State(6) // Flanders\n"
        );
        // The edit covers exactly the literal: surrounding bytes identical.
        let EditOp::ReplaceText { start, end, .. } = a else {
            panic!()
        };
        assert_eq!(&text[start as usize..end as usize], "State(34)");
    }

    #[test]
    fn repick_replaces_existing_comment() {
        for (text, want) in [
            ("x = State(6) // Flanders\n", "x = State(34) // Wallonia\n"),
            (
                "x = State(6)  // Flanders\r\ny",
                "x = State(34)  // Wallonia\r\ny",
            ),
            (
                "f(State(6) /* Flanders */, 1)\n",
                "f(State(34) /* Wallonia */, 1)\n",
            ),
            // Name comment at the end of the line, after other code.
            (
                "IndustryBranch(State(6), Industry)    // Flanders (coastal)\n",
                "IndustryBranch(State(34), Industry)    // Wallonia\n",
            ),
            // A comment that is not the value's name stays.
            (
                "f(State(6), 1) // TODO later\n",
                "f(State(34) /* Wallonia */, 1) // TODO later\n",
            ),
            // A list carries its names inside.
            (
                "x = State(6) // Flanders\n",
                "x = [State(6) /* Flanders */, State(34) /* Wallonia */]\n",
            ),
            (
                "for Country BEL /* Belgium */ {",
                "for Country FRA /* France */ {",
            ),
        ] {
            let lits = find_literals(text, &TagOracle::heuristic());
            let l = lits
                .iter()
                .find(|l| l.kind != MapLitKind::Country || text.contains("for"));
            let l = l.unwrap();
            let p = match l.kind {
                MapLitKind::Country => Picked::Country("FRA".into()),
                _ if want.contains('[') => Picked::States(vec![6, 34]),
                _ => Picked::State(34),
            };
            assert_eq!(apply(text, &rep(text, l.range.clone(), &p)), want, "{text}");
        }
    }

    #[test]
    fn unknown_names_write_no_comment() {
        let text = "x = State(6) // Flanders\n";
        let lits = find_literals(text, &TagOracle::heuristic());
        let op = replace_value(
            Path::new("a"),
            text,
            lits[0].range.clone(),
            &Picked::State(7),
        );
        assert_eq!(apply(text, &op), "x = State(7)\n");
    }

    #[test]
    fn insert_at_cursor() {
        let text = "a = \nf(, 2)\n";
        let ins = |at, p: Picked| {
            pick::with_names(&pick_names(), || insert_value(Path::new("a"), text, at, &p))
        };
        assert_eq!(
            apply(text, &ins(4, Picked::State(6))),
            "a = State(6) // Flanders\nf(, 2)\n"
        );
        assert_eq!(
            apply(text, &ins(7, Picked::Country("BEL".into()))),
            "a = \nf(BEL /* Belgium */, 2)\n"
        );
        assert_eq!(
            apply(text, &ins(4, Picked::Province(1234))),
            "a = Province(1234) // Wallonia, province 1234\nf(, 2)\n"
        );
    }

    #[test]
    fn hover_lines() {
        let names = Names::from_game(&game());
        let lit = |kind, id: &str| MapLiteral {
            kind,
            id: id.into(),
            range: 0..1,
        };
        assert_eq!(
            names.hover_text(&lit(MapLitKind::State, "6")),
            "State 6 · Flanders, owner BEL"
        );
        assert_eq!(
            names.hover_text(&lit(MapLitKind::State, "999")),
            "State 999"
        );
        assert_eq!(
            names.hover_text(&lit(MapLitKind::Province, "6446")),
            "Province 6446 · Brussels (State 6 · Flanders)"
        );
        assert_eq!(
            names.hover_text(&lit(MapLitKind::Province, "1234")),
            "Province 1234 · State 34 · Wallonia"
        );
        assert_eq!(
            names.hover_text(&lit(MapLitKind::Country, "BEL")),
            "BEL · Belgium"
        );
    }

    #[test]
    fn parse_current_values() {
        assert_eq!(
            parse_value(" State(6) ", PickKind::State),
            Some(Picked::State(6))
        );
        assert_eq!(
            parse_value("BEL", PickKind::Country),
            Some(Picked::Country("BEL".into()))
        );
        assert_eq!(parse_value("State(6).owner", PickKind::State), None);
        assert_eq!(parse_value("capital", PickKind::State), None);
        assert_eq!(parse_value("BEL", PickKind::State), None);
        assert_eq!(
            parse_value("[State(6), State(7)]", PickKind::States),
            Some(Picked::States(vec![6, 7]))
        );
        assert_eq!(
            parse_value("[]", PickKind::Countries),
            Some(Picked::Countries(vec![]))
        );
        assert_eq!(parse_value("State(6)", PickKind::States), None);
    }

    #[test]
    fn requests_preselect_and_write_file_offsets() {
        // A code box showing a piece of the file from byte 10.
        let piece = "x = State(6) // Flanders\nf(BEL)\n";
        let lits = find_literals(piece, &TagOracle::heuristic());
        let req = repick_request(Path::new("src/a.march"), piece, 10, &lits[0]);
        assert_eq!(req.kind, PickKind::State);
        assert_eq!(req.current, Some(Picked::State(6)));
        let ops = pick::with_names(&pick_names(), || (req.on_pick)(&Picked::State(34)));
        assert_eq!(
            ops,
            vec![EditOp::ReplaceText {
                file: "src/a.march".into(),
                start: 14,
                end: 34,
                text: "State(34) // Wallonia".into(),
            }]
        );
        let req = repick_request(Path::new("a"), piece, 0, &lits[1]);
        assert_eq!(req.kind, PickKind::Country);
        assert_eq!(req.current, Some(Picked::Country("BEL".into())));

        let req = insert_request(Path::new("a"), piece, 10, 4, PickKind::Province);
        assert_eq!((req.kind, req.current.clone()), (PickKind::Province, None));
        let ops = (req.on_pick)(&Picked::Province(7));
        let EditOp::ReplaceText {
            start, end, text, ..
        } = &ops[0]
        else {
            panic!()
        };
        assert_eq!((*start, *end, text.as_str()), (14, 14, "Province(7)"));
    }
}
