//! What each editor gesture writes: user intents → one minimal
//! `march_edit::EditOp` over the current text of the setup's file.
//!
//! - A value is replaced in place (`stability = 45%` → `65%`), or a line
//!   is added to the right block, creating the blocks it needs
//!   (`politics { … }`, `at "1939.1.1" { … }`), or the whole
//!   `setup TAG { … }` when the project has none yet.
//! - "Reset to game" removes exactly that entry (its line, or the entry
//!   and its `;` on a shared line); a block left empty goes with it.
//! - List items are added to / taken out of the `+=` / `-=` lists; adding
//!   back something removed just takes it out of the `-=` list.
//!
//! Every function reads spans from a [`SetupModel`] of the same text, so
//! one gesture is one op.

use crate::fields::{self, AT, Field};
use crate::model::{Body, Entry, Group, Op, SetupModel};
use march_edit::EditOp;
use march_gamepack::start::Date;
use std::ops::Range;

/// Which part of the setup an edit goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    /// The top level: the game's start, carried forward.
    Base,
    /// `at <date> { … }`: from that bookmark on.
    At(Date),
}

/// A block that can take new lines.
struct Container<'a> {
    body: &'a Body,
    start: usize,
    open: usize,
    close: usize,
}

impl<'a> Container<'a> {
    fn of(g: &'a Group) -> Self {
        Container {
            body: &g.body,
            start: g.range.start,
            open: g.open,
            close: g.close,
        }
    }
}

/// One block on the way to a new line: `name [arg]`.
#[derive(Debug, Clone)]
struct Seg {
    name: String,
    arg: Option<String>,
}

fn seg(name: &str) -> Seg {
    Seg {
        name: name.to_owned(),
        arg: None,
    }
}

fn find<'a>(body: &'a Body, s: &Seg) -> Option<&'a Group> {
    body.groups.iter().find(|g| {
        g.name == s.name
            && match (&s.arg, &g.arg) {
                (None, None) => true,
                (Some(a), Some(b)) if s.name == AT => {
                    fields::parse_date(a).is_some()
                        && fields::parse_date(a) == fields::parse_date(b)
                }
                (Some(a), Some(b)) => a.trim_matches('"') == b,
                _ => false,
            }
    })
}

/// The leading whitespace of the line holding byte `at`.
fn indent_of(text: &str, at: usize) -> String {
    let ls = text[..at.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    text[ls..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

/// `segs` around `line`, as lines (relative indentation).
fn nest(segs: &[Seg], line: &str) -> Vec<String> {
    match segs.split_first() {
        None => line.lines().map(str::to_owned).collect(),
        Some((s, rest)) => {
            let head = match &s.arg {
                Some(a) => format!("{} {a} {{", s.name),
                None => format!("{} {{", s.name),
            };
            let mut out = vec![head];
            out.extend(nest(rest, line).into_iter().map(|l| format!("    {l}")));
            out.push("}".to_owned());
            out
        }
    }
}

/// `segs` around `line` on one line (`politics { ruling = x }`).
fn nest_inline(segs: &[Seg], line: &str) -> String {
    match segs.split_first() {
        None => line.lines().map(str::trim).collect::<Vec<_>>().join("; "),
        Some((s, rest)) => {
            let inner = nest_inline(rest, line);
            match &s.arg {
                Some(a) => format!("{} {a} {{ {inner} }}", s.name),
                None => format!("{} {{ {inner} }}", s.name),
            }
        }
    }
}

/// Inserts `segs { line }` at the end of container `c`.
fn insert_into(
    text: &str,
    file: &std::path::Path,
    c: &Container<'_>,
    segs: &[Seg],
    line: &str,
) -> EditOp {
    let base = indent_of(text, c.start);
    let child = format!("{base}    ");
    let inner = &text[c.open..c.close];
    let lines = nest(segs, line);
    let block = lines.join(&format!("\n{child}"));
    let (start, end, new) = if inner.trim().is_empty() {
        (c.open, c.close, format!("\n{child}{block}\n{base}"))
    } else if inner.contains('\n') {
        let close_line = text[..c.close].rfind('\n').map_or(0, |i| i + 1);
        if close_line > c.open && text[close_line..c.close].trim().is_empty() {
            (close_line, close_line, format!("{child}{block}\n"))
        } else {
            (c.close, c.close, format!("\n{child}{block}\n{base}"))
        }
    } else {
        let at = c.open + inner.trim_end().len();
        (at, at, format!("; {}", nest_inline(segs, line)))
    };
    EditOp::ReplaceText {
        file: file.to_owned(),
        start: start as u32,
        end: end as u32,
        text: new,
    }
}

fn where_segs(w: Where) -> Vec<Seg> {
    match w {
        Where::Base => Vec::new(),
        Where::At(d) => vec![Seg {
            name: AT.to_owned(),
            arg: Some(fields::date_text(d)),
        }],
    }
}

/// Adds `line` inside the blocks `path` of layer `w`, creating what is
/// missing (the setup itself included).
fn insert(text: &str, m: &SetupModel, w: Where, path: &[&str], line: &str) -> EditOp {
    let mut segs = where_segs(w);
    segs.extend(path.iter().map(|p| seg(p)));
    if !m.exists {
        let body = nest(&segs, line)
            .into_iter()
            .map(|l| format!("    {l}"))
            .collect::<Vec<_>>()
            .join("\n");
        return EditOp::AddDecl {
            file: m.path.file.clone(),
            parent: None,
            text: format!("{} {} {{\n{body}\n}}", fields::KEYWORD, m.tag),
        };
    }
    let mut c = Container {
        body: &m.body,
        start: m.range.start,
        open: m.open,
        close: m.close,
    };
    let mut i = 0;
    while i < segs.len() {
        match find(c.body, &segs[i]) {
            Some(g) => {
                c = Container::of(g);
                i += 1;
            }
            None => break,
        }
    }
    insert_into(text, &m.path.file, &c, &segs[i..], line)
}

/// The body of layer `w` (`None`: no `at` block for that date yet).
pub fn layer_body(m: &SetupModel, w: Where) -> Option<&Body> {
    match w {
        Where::Base => Some(&m.body),
        Where::At(d) => m.at_group(d).map(|g| &g.body),
    }
}

/// The byte range a removal of `range` takes: its whole line when it is
/// alone on it, else the entry and its `;`.
fn removal(text: &str, range: Range<usize>) -> Range<usize> {
    let ls = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let le = text[range.end..]
        .find('\n')
        .map_or(text.len(), |i| range.end + i + 1);
    let before = &text[ls..range.start];
    let after = &text[range.end..le];
    let after_code = after.trim_start_matches([' ', '\t', ';']).trim();
    if before.trim().is_empty() && (after_code.is_empty() || after_code.starts_with("//")) {
        let end = if after_code.starts_with("//") {
            range.end
        } else {
            le
        };
        return if end == le { ls..le } else { range };
    }
    // Shared line: take the `;` (and spaces) after it, else the one before.
    let rest = &text[range.end..];
    let semi = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if rest[semi..].starts_with(';') {
        let tail = &rest[semi + 1..];
        let spaces = tail.len() - tail.trim_start_matches([' ', '\t']).len();
        return range.start..range.end + semi + 1 + spaces;
    }
    let lead = before.trim_end_matches([' ', '\t']);
    if lead.ends_with(';') {
        return ls + lead.len() - 1..range.end;
    }
    range
}

fn replace(m: &SetupModel, range: Range<usize>, text: String) -> EditOp {
    EditOp::ReplaceText {
        file: m.path.file.clone(),
        start: range.start as u32,
        end: range.end as u32,
        text,
    }
}

/// The groups holding byte `at`, outermost first.
fn ancestors(body: &Body, at: usize) -> Vec<&Group> {
    for g in &body.groups {
        if g.open <= at && at < g.close {
            let mut out = vec![g];
            out.extend(ancestors(&g.body, at));
            return out;
        }
    }
    Vec::new()
}

/// Removes `range` (an entry or group inside the setup); a block it
/// leaves empty goes too (never the setup itself).
fn remove_range(text: &str, m: &SetupModel, range: Range<usize>) -> EditOp {
    let mut target = range;
    for g in ancestors(&m.body, target.start).into_iter().rev() {
        if g.body.len() == 1 {
            target = g.range.clone();
        } else {
            break;
        }
    }
    replace(m, removal(text, target), String::new())
}

/// "Reset to game": takes `entry` out of the code.
pub fn reset(text: &str, m: &SetupModel, entry: &Entry) -> EditOp {
    remove_range(text, m, entry.range.clone())
}

/// Resets every entry of `field` in layer `w` (a map field: its block).
pub fn reset_field(text: &str, m: &SetupModel, w: Where, field: Field) -> Option<EditOp> {
    let body = layer_body(m, w)?;
    if field.kind() == crate::fields::FieldKind::Map {
        let g = body.group_at(field.path())?;
        return Some(remove_range(text, m, g.range.clone()));
    }
    let entries = body.entries_at(field.path());
    match entries.as_slice() {
        [] => None,
        [one] => Some(reset(text, m, one)),
        // Several lines (`spirits += …` and `spirits -= …`): from the
        // first to the last, when nothing else is between them.
        [first, .., last] => {
            let between = &text[first.range.end..last.range.start];
            let others = entries.len() - 2;
            let lines = between.lines().filter(|l| !l.trim().is_empty()).count();
            if lines <= others {
                Some(remove_range(text, m, first.range.start..last.range.end))
            } else {
                Some(reset(text, m, last))
            }
        }
    }
}

/// Sets a scalar field in layer `w` (`value`: MARCH source). `None`: it
/// already is that.
pub fn set_scalar(
    text: &str,
    m: &SetupModel,
    w: Where,
    field: Field,
    value: &str,
) -> Option<EditOp> {
    let value = value.trim();
    if let Some(e) = layer_body(m, w).and_then(|b| b.scalar(field)) {
        return (e.value != value).then(|| replace(m, e.value_range.clone(), value.to_owned()));
    }
    let (key, parents) = field.path().split_last()?;
    Some(insert(text, m, w, parents, &format!("{key} = {value}")))
}

/// The entry of `field` with `op` in layer `w` holding `id`, and its index.
fn holding<'a>(
    m: &'a SetupModel,
    w: Where,
    field: Field,
    op: Op,
    id: &str,
) -> Option<(&'a Entry, usize)> {
    layer_body(m, w)?
        .entries_at(field.path())
        .into_iter()
        .filter(|e| e.op == op)
        .find_map(|e| {
            let i = e.items.as_ref()?.iter().position(|it| it.id() == id)?;
            Some((e, i))
        })
}

/// Takes item `i` out of a list entry (the entry goes when it was the last).
fn remove_item_at(text: &str, m: &SetupModel, e: &Entry, i: usize) -> EditOp {
    let items = e.items.as_deref().unwrap_or_default();
    if items.len() <= 1 {
        return remove_range(text, m, e.range.clone());
    }
    let range = if i + 1 < items.len() {
        items[i].range.start..items[i + 1].range.start
    } else {
        items[i - 1].range.end..items[i].range.end
    };
    replace(m, range, String::new())
}

/// Appends `item` to a list entry.
fn append_item(m: &SetupModel, e: &Entry, item: &str) -> EditOp {
    match e.items.as_deref().and_then(<[_]>::last) {
        Some(last) => replace(m, last.range.end..last.range.end, format!(", {item}")),
        None => {
            let close = e.value_range.end.saturating_sub(1);
            replace(m, close..close, item.to_owned())
        }
    }
}

/// Adds `item` (as written: `game.x`, `NED`) to list `field` in layer
/// `w`: takes it out of the `-=` list when it was removed, else adds it to
/// the `+=` list. `None`: already there.
pub fn add_item(text: &str, m: &SetupModel, w: Where, field: Field, item: &str) -> Option<EditOp> {
    let id = fields::item_id(item);
    if let Some((e, i)) = holding(m, w, field, Op::Sub, id) {
        return Some(remove_item_at(text, m, e, i));
    }
    if holding(m, w, field, Op::Add, id).is_some() {
        return None;
    }
    let adds = layer_body(m, w)
        .map(|b| b.entries_at(field.path()))
        .unwrap_or_default();
    if let Some(e) = adds
        .into_iter()
        .find(|e| e.op == Op::Add && e.items.is_some())
    {
        return Some(append_item(m, e, item));
    }
    let (key, parents) = field.path().split_last()?;
    Some(insert(text, m, w, parents, &format!("{key} += [{item}]")))
}

/// Removes `item` from list `field` in layer `w`: out of the `+=` list
/// when the mod added it, else (`in_game`: the game's start has it) into
/// the `-=` list. `None`: nothing to do.
pub fn remove_item(
    text: &str,
    m: &SetupModel,
    w: Where,
    field: Field,
    item: &str,
    in_game: bool,
) -> Option<EditOp> {
    let id = fields::item_id(item);
    if let Some((e, i)) = holding(m, w, field, Op::Add, id) {
        return Some(remove_item_at(text, m, e, i));
    }
    if !in_game || holding(m, w, field, Op::Sub, id).is_some() {
        return None;
    }
    let subs = layer_body(m, w)
        .map(|b| b.entries_at(field.path()))
        .unwrap_or_default();
    if let Some(e) = subs
        .into_iter()
        .find(|e| e.op == Op::Sub && e.items.is_some())
    {
        return Some(append_item(m, e, item));
    }
    let (key, parents) = field.path().split_last()?;
    Some(insert(text, m, w, parents, &format!("{key} -= [{item}]")))
}

/// Writes a whole map block (`popularity { democratic = 60%; … }`) in
/// layer `w`, replacing what it held.
pub fn set_map(
    text: &str,
    m: &SetupModel,
    w: Where,
    field: Field,
    entries: &[(String, String)],
) -> Option<EditOp> {
    let inner = entries
        .iter()
        .map(|(k, v)| format!("{k} = {v}"))
        .collect::<Vec<_>>()
        .join("; ");
    if let Some(g) = layer_body(m, w).and_then(|b| b.group_at(field.path())) {
        let new = format!(" {inner} ");
        return (text[g.open..g.close] != new).then(|| replace(m, g.open..g.close, new));
    }
    let (key, parents) = field.path().split_last()?;
    Some(insert(text, m, w, parents, &format!("{key} {{ {inner} }}")))
}

/// Sets (or, `None`, removes) one key of a map field in layer `w`
/// (`opinion { NED = 20 }`).
pub fn set_map_key(
    text: &str,
    m: &SetupModel,
    w: Where,
    field: Field,
    key: &str,
    value: Option<&str>,
) -> Option<EditOp> {
    let existing = layer_body(m, w).and_then(|b| {
        b.map(field)
            .into_iter()
            .rfind(|e| e.key == key && e.op == Op::Set)
    });
    match (existing, value) {
        (Some(e), Some(v)) => {
            (e.value != v.trim()).then(|| replace(m, e.value_range.clone(), v.trim().to_owned()))
        }
        (Some(e), None) => Some(reset(text, m, e)),
        (None, None) => None,
        (None, Some(v)) => Some(insert(
            text,
            m,
            w,
            field.path(),
            &format!("{key} = {}", v.trim()),
        )),
    }
}

/// The file a new setup goes into: next to the project's other setups,
/// else `src/main.march`, else the first file (`files`: the project's
/// files; `setups`: files that already hold a setup).
pub fn setup_file(
    setups: &[std::path::PathBuf],
    files: &[std::path::PathBuf],
) -> std::path::PathBuf {
    if let Some(f) = setups.first() {
        return f.clone();
    }
    let main = std::path::Path::new("src/main.march");
    if files.iter().any(|f| f == main) || files.is_empty() {
        return main.to_owned();
    }
    files[0].clone()
}

/// One step of a gesture that makes several changes.
pub type Step<'a> = Box<dyn Fn(&str, &SetupModel) -> Option<EditOp> + 'a>;

/// Several changes as one edit (one undo step): each step runs on the
/// text left by the ones before; the result is one `ReplaceText` over
/// what changed (or one `AddDecl` when the setup does not exist yet).
pub fn combine(text: &str, m: &SetupModel, steps: &[Step<'_>]) -> Option<EditOp> {
    let fresh = !m.exists;
    let mut cur = if fresh {
        format!("{} {} {{\n}}\n", fields::KEYWORD, m.tag)
    } else {
        text.to_owned()
    };
    for step in steps {
        let model = SetupModel::read(&cur, &m.path).ok()?;
        let Some(EditOp::ReplaceText {
            start,
            end,
            text: t,
            ..
        }) = step(&cur, &model)
        else {
            continue;
        };
        cur.replace_range(start as usize..end as usize, &t);
    }
    if fresh {
        let decl = cur.trim_end();
        return (!decl.ends_with("{\n}")).then(|| EditOp::AddDecl {
            file: m.path.file.clone(),
            parent: None,
            text: decl.to_owned(),
        });
    }
    if cur == text {
        return None;
    }
    let prefix = text
        .bytes()
        .zip(cur.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let max_suffix = text.len().min(cur.len()) - prefix;
    let suffix = text
        .bytes()
        .rev()
        .zip(cur.bytes().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    // Keep the edit on character boundaries.
    let mut start = prefix;
    while !text.is_char_boundary(start) || !cur.is_char_boundary(start) {
        start -= 1;
    }
    let (mut end_old, mut end_new) = (text.len() - suffix, cur.len() - suffix);
    while !text.is_char_boundary(end_old) || !cur.is_char_boundary(end_new) {
        end_old += 1;
        end_new += 1;
    }
    Some(EditOp::ReplaceText {
        file: m.path.file.clone(),
        start: start as u32,
        end: end_old as u32,
        text: cur[start..end_new].to_owned(),
    })
}
