//! What each editor gesture writes: user intents → `march_edit::EditOp`.
//! Pure functions over an [`ArmyModel`] read from the current text, so the
//! spans always match the document. Every gesture is **one**
//! `EditOp::ReplaceText` (one undo step) touching only the text it
//! changes; gestures that change several places (moving several divisions,
//! renaming a template used by divisions) replace the smallest range that
//! holds all of them, with the bytes between kept as they were.

use crate::model::{ArmyBlock, ArmyModel, Entry, line_indent};
use crate::syntax::{self as kw, MAX_COLUMNS, MAX_ROWS, MAX_SUPPORT};
use march_edit::EditOp;
use march_gamepack::start::{AirWingStart, DivisionStart, ProductionStart, TemplateStart};
use march_studio_inspector::model::text::quote;
use std::ops::Range;
use std::path::Path;

/// A slot of the template designer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// Column (regiment) and row (battalion), from 0.
    Regiment { col: usize, row: usize },
    /// Support company, from 0.
    Support(usize),
}

/// Why a slot cannot be set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotError {
    /// Past 5 × 5 regiments or 5 support companies.
    OutOfBounds,
    /// The template is already over-full (written by hand): fix it in code.
    OverFull,
}

/// Whether a template is within the game's limits.
pub fn fits(t: &TemplateStart) -> bool {
    t.regiments.len() <= MAX_COLUMNS
        && t.regiments.iter().all(|c| c.len() <= MAX_ROWS)
        && t.support.len() <= MAX_SUPPORT
}

/// One replacement in a file.
fn replace(file: &Path, range: Range<usize>, text: impl Into<String>) -> EditOp {
    EditOp::ReplaceText {
        file: file.to_owned(),
        start: range.start as u32,
        end: range.end as u32,
        text: text.into(),
    }
}

/// Several replacements as one edit: the range from the first to the last,
/// with the text between them kept. `None` when nothing changes.
fn combine(text: &str, file: &Path, mut edits: Vec<(Range<usize>, String)>) -> Option<EditOp> {
    edits.retain(|(r, t)| text.get(r.clone()) != Some(t.as_str()));
    edits.sort_by_key(|(r, _)| r.start);
    let start = edits.first()?.0.start;
    let end = edits.iter().map(|(r, _)| r.end).max()?;
    let mut out = String::new();
    let mut at = start;
    for (r, t) in &edits {
        if r.start < at {
            continue; // overlapping: keep the first
        }
        out.push_str(&text[at..r.start]);
        out.push_str(t);
        at = r.end;
    }
    out.push_str(&text[at..end]);
    Some(replace(file, start..end, out))
}

/// Start of the line holding `at`.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// The range removing `span`: whole lines when it is alone on them, else
/// just the span.
fn removal(text: &str, span: Range<usize>) -> Range<usize> {
    let ls = line_start(text, span.start);
    let before_blank = text[ls..span.start].trim().is_empty();
    let le = text[span.end..]
        .find('\n')
        .map_or(text.len(), |i| span.end + i);
    let after_blank = text[span.end..le].trim().is_empty();
    if before_blank && after_blank {
        ls..(le + 1).min(text.len())
    } else {
        span
    }
}

/// Sets (`Some`) or removes (`None`) field `key` of an entry. `None` when
/// nothing changes.
pub fn set_field(
    text: &str,
    file: &Path,
    entry: &Entry,
    key: &str,
    value: Option<&str>,
) -> Option<EditOp> {
    match (entry.fields.get(key), value) {
        (Some((_, v)), Some(new)) => {
            (text.get(v.clone()) != Some(new)).then(|| replace(file, v.clone(), new))
        }
        (Some((whole, _)), None) => Some(replace(file, remove_field(text, entry, whole), "")),
        (None, None) => None,
        (None, Some(new)) => {
            let (open, close) = (entry.open?, entry.close?);
            let inside = &text[open..close];
            if entry.one_line {
                if inside.trim().is_empty() {
                    return Some(replace(file, open..close, format!(" {key} = {new} ")));
                }
                let end = open + inside.trim_end().len();
                let sep = if inside.trim_end().ends_with(';') {
                    " "
                } else {
                    "; "
                };
                Some(replace(file, end..end, format!("{sep}{key} = {new}")))
            } else {
                let at = line_start(text, close);
                let indent = format!("{}    ", line_indent(text, entry.span.start));
                if text[at..close].trim().is_empty() {
                    Some(replace(file, at..at, format!("{indent}{key} = {new}\n")))
                } else {
                    Some(replace(
                        file,
                        close..close,
                        format!("\n{indent}{key} = {new}\n"),
                    ))
                }
            }
        }
    }
}

/// The range that removes field `whole` with its separator.
fn remove_field(text: &str, entry: &Entry, whole: &Range<usize>) -> Range<usize> {
    if !entry.one_line {
        let r = removal(text, whole.clone());
        if r != *whole {
            return r;
        }
    }
    let after = &text[whole.end..];
    let skip = after.len() - after.trim_start_matches([' ', '\t']).len();
    if after[skip..].starts_with(';') {
        let rest = &after[skip + 1..];
        let sp = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        return whole.start..whole.end + skip + 1 + sp;
    }
    let before = &text[..whole.start];
    let trimmed = before.trim_end_matches([' ', '\t']);
    if trimmed.ends_with(';') {
        return trimmed.len() - 1..whole.end;
    }
    whole.clone()
}

/// The `army { … }` copied into a setup that has none: `army` (MARCH
/// text of a whole `army { … }` block, any indentation) re-indented and
/// inserted before the setup's closing brace. `None` when the setup
/// already has an army.
pub fn own_army(text: &str, file: &Path, m: &ArmyModel, army: &str) -> Option<EditOp> {
    if m.army.is_some() {
        return None;
    }
    let block = reindent(army, &format!("{}    ", m.setup.indent));
    if !m.written {
        // The setup itself, at the end of the file.
        let end = text.len();
        let sep = match text {
            "" => "",
            t if t.ends_with("\n\n") => "",
            t if t.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        return Some(replace(
            file,
            end..end,
            format!("{sep}{} {} {{\n{block}\n}}\n", kw::SETUP, m.setup.name),
        ));
    }
    let close = m.setup.close;
    let ls = line_start(text, close);
    if text[ls..close].trim().is_empty() {
        Some(replace(file, ls..ls, format!("{block}\n")))
    } else {
        Some(replace(
            file,
            close..close,
            format!("\n{block}\n{}", m.setup.indent),
        ))
    }
}

/// `text`'s lines with their common indentation replaced by `indent`
/// (blank lines empty; leading and trailing blank lines dropped).
fn reindent(text: &str, indent: &str) -> String {
    let lines: Vec<&str> = text.trim_matches('\n').lines().collect();
    let base = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else {
                format!("{indent}{}", l.get(base..).unwrap_or(l.trim_start()))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// "Also keep an army for players without them": the setup's army (which
/// needs `dlcs`) moves into `withDlc "A" { withDlc "B" { army { … } } }`
/// as it is, and `base` (the game's army for a player without them) takes
/// its place as the army for everyone else. One edit. `None` without an
/// army or without DLC.
pub fn keep_army_without(
    text: &str,
    file: &Path,
    m: &ArmyModel,
    base: &str,
    dlcs: &[String],
) -> Option<EditOp> {
    let b = m.army.as_ref()?;
    if dlcs.is_empty() {
        return None;
    }
    let ls = line_start(text, b.span.start);
    let indent = line_indent(text, b.span.start);
    let own = text.get(ls..b.span.end)?;
    let mut out = reindent(base, &indent);
    out.push('\n');
    let mut open = indent.clone();
    for d in dlcs {
        out.push_str(&format!("{open}{} {} {{\n", kw::WITH_DLC, quote(d)));
        open.push_str("    ");
    }
    out.push_str(&reindent(own, &open));
    out.push('\n');
    for _ in dlcs {
        open.truncate(open.len() - 4);
        out.push_str(&format!("{open}}}\n"));
    }
    out.pop();
    Some(replace(file, ls..b.span.end, out))
}

/// The entries of the army in source order (kinds: 0 template, 1 division,
/// 2 air wing, 3 production).
fn entries(b: &ArmyBlock) -> impl Iterator<Item = (u8, &Entry)> {
    b.templates
        .iter()
        .map(|e| (0, e))
        .chain(b.divisions.iter().map(|e| (1, e)))
        .chain(b.air_wings.iter().map(|e| (2, e)))
        .chain(b.production.iter().map(|e| (3, e)))
}

/// Inserts `entry_text` (already indented) after the last entry of `kind`
/// or of an earlier kind, else at the start of the army.
fn insert_entry(text: &str, file: &Path, b: &ArmyBlock, kind: u8, entry_text: &str) -> EditOp {
    let after = entries(b)
        .filter(|(k, _)| *k <= kind)
        .map(|(_, e)| e.span.end)
        .max();
    if let Some(at) = after {
        return replace(file, at..at, format!("\n{entry_text}"));
    }
    let open = text[b.span.clone()]
        .find('{')
        .map_or(b.span.start, |i| b.span.start + i + 1);
    if entries(b).next().is_none() && b.others.is_empty() {
        let outer = line_indent(text, b.span.start);
        return replace(file, open..b.close, format!("\n{entry_text}\n{outer}"));
    }
    replace(file, open..open, format!("\n{entry_text}"))
}

fn remove_entry(text: &str, file: &Path, e: &Entry) -> EditOp {
    replace(file, removal(text, e.span.clone()), "")
}

// ---- templates ---------------------------------------------------------------

/// The template's columns after setting (`Some`) or clearing (`None`) a
/// slot. Columns stay packed: a battalion set below a column's last goes
/// at its end, one set in an empty column starts a new column after the
/// last; clearing the last battalion of a column removes the column.
pub fn with_slot(
    t: &TemplateStart,
    slot: Slot,
    unit: Option<&str>,
) -> Result<TemplateStart, SlotError> {
    if !fits(t) {
        return Err(SlotError::OverFull);
    }
    let mut t = t.clone();
    match slot {
        Slot::Regiment { col, row } => {
            if col >= MAX_COLUMNS || row >= MAX_ROWS {
                return Err(SlotError::OutOfBounds);
            }
            match unit {
                Some(u) => match t.regiments.get_mut(col) {
                    Some(c) if row < c.len() => c[row] = u.to_owned(),
                    Some(c) => c.push(u.to_owned()),
                    None => t.regiments.push(vec![u.to_owned()]),
                },
                None => {
                    if let Some(c) = t.regiments.get_mut(col)
                        && row < c.len()
                    {
                        c.remove(row);
                        if c.is_empty() {
                            t.regiments.remove(col);
                        }
                    }
                }
            }
        }
        Slot::Support(i) => {
            if i >= MAX_SUPPORT {
                return Err(SlotError::OutOfBounds);
            }
            match unit {
                Some(u) if i < t.support.len() => t.support[i] = u.to_owned(),
                Some(u) => t.support.push(u.to_owned()),
                None if i < t.support.len() => {
                    t.support.remove(i);
                }
                None => {}
            }
        }
    }
    Ok(t)
}

/// Writes template `idx`'s regiments and support as `t` has them.
pub fn write_template(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    t: &TemplateStart,
) -> Option<EditOp> {
    let e = b.templates.get(idx)?;
    let old = b.data.templates.get(idx)?;
    if old.regiments != t.regiments {
        let value = kw::regiments(&t.regiments);
        if old.support == t.support {
            return set_field(text, file, e, kw::REGIMENTS, Some(&value));
        }
    }
    if old.support != t.support {
        let value = (!t.support.is_empty()).then(|| kw::list(&t.support));
        if old.regiments == t.regiments {
            return set_field(text, file, e, kw::SUPPORT, value.as_deref());
        }
    }
    if old.regiments == t.regiments && old.support == t.support {
        return None;
    }
    // Both changed: the whole template (its name and kept parts too).
    let indent = line_indent(text, e.span.start);
    let written = TemplateStart {
        name: b.game_name(idx).to_owned(),
        verbatim: old.verbatim.clone(),
        names_group: old.names_group.clone(),
        ..t.clone()
    };
    let new = kw::template_text(&old.name, &written, &indent);
    Some(replace(
        file,
        e.span.clone(),
        new.trim_start_matches([' ', '\t']).to_owned(),
    ))
}

/// Sets or clears one slot of template `idx`.
pub fn set_slot(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    slot: Slot,
    unit: Option<&str>,
) -> Result<Option<EditOp>, SlotError> {
    let t = b.data.templates.get(idx).ok_or(SlotError::OutOfBounds)?;
    let new = with_slot(t, slot, unit)?;
    Ok(write_template(text, file, b, idx, &new))
}

/// A template key not used by another template: `base`, `base2`, …
pub fn free_template_name(b: &ArmyBlock, base: &str) -> String {
    let taken: Vec<String> = b.data.templates.iter().map(|t| t.name.clone()).collect();
    kw::template_key(base, &taken)
}

/// Adds an empty template with key `key` after the last one.
pub fn add_template(text: &str, file: &Path, b: &ArmyBlock, key: &str) -> EditOp {
    let t = TemplateStart {
        name: key.to_owned(),
        ..Default::default()
    };
    insert_entry(text, file, b, 0, &kw::template_text(key, &t, &b.indent))
}

/// Sets template `idx`'s name in the game (`name = "…"`); empty or the
/// key itself removes the field.
pub fn set_template_game_name(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    name: &str,
) -> Option<EditOp> {
    let e = b.templates.get(idx)?;
    let key = &b.data.templates.get(idx)?.name;
    let name = name.trim();
    let value = (!name.is_empty() && name != key).then(|| quote(name));
    set_field(text, file, e, kw::NAME, value.as_deref())
}

pub fn remove_template(text: &str, file: &Path, b: &ArmyBlock, idx: usize) -> Option<EditOp> {
    Some(remove_entry(text, file, b.templates.get(idx)?))
}

/// Renames template `idx` and every division using it (one edit).
pub fn rename_template(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    new: &str,
) -> Option<EditOp> {
    let new = new.trim();
    let old = b.data.templates.get(idx)?;
    if !kw::is_ident(new) || new == old.name || b.template(new).is_some() {
        return None;
    }
    let written = new.to_owned();
    let mut edits = vec![(b.templates[idx].name.clone()?, written.clone())];
    for (d, e) in b.data.divisions.iter().zip(&b.divisions) {
        if d.template == old.name
            && let Some(v) = e.value(kw::OF_TEMPLATE)
        {
            edits.push((v, written.clone()));
        }
    }
    combine(text, file, edits)
}

// ---- divisions ---------------------------------------------------------------

/// Sets (`Some`) or removes a field of division `idx` (`experience` →
/// `"10%"`).
pub fn set_division_field(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    key: &str,
    value: Option<&str>,
) -> Option<EditOp> {
    set_field(text, file, b.divisions.get(idx)?, key, value)
}

/// Names division `idx` (`None`: the next name from the template's list).
pub fn set_division_name(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    name: Option<&str>,
) -> Option<EditOp> {
    let e = b.divisions.get(idx)?;
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    match (&e.name, name) {
        (Some(r), Some(n)) => {
            let q = quote(n);
            (text.get(r.clone()) != Some(q.as_str())).then(|| replace(file, r.clone(), q))
        }
        (None, Some(n)) => {
            let at = e.span.start + kw::DIVISION.len();
            Some(replace(file, at..at, format!(" {}", quote(n))))
        }
        (Some(r), None) => Some(replace(file, e.span.start + kw::DIVISION.len()..r.end, "")),
        (None, None) => None,
    }
}

/// Moves divisions `indices` to `province` (one edit).
pub fn move_divisions(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    indices: &[usize],
    province: u32,
) -> Option<EditOp> {
    let value = kw::province(province);
    let mut edits = Vec::new();
    for &i in indices {
        let e = b.divisions.get(i)?;
        match e.value(kw::AT) {
            Some(v) => edits.push((v, value.clone())),
            None => return set_field(text, file, e, kw::AT, Some(&value)),
        }
    }
    combine(text, file, edits)
}

/// Adds a division of `template` at `province` (named from the list).
pub fn add_division(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    template: &str,
    province: u32,
) -> EditOp {
    let d = DivisionStart {
        template: template.to_owned(),
        province,
        ..Default::default()
    };
    insert_entry(text, file, b, 1, &kw::division_text(&d, &b.indent))
}

pub fn remove_division(text: &str, file: &Path, b: &ArmyBlock, idx: usize) -> Option<EditOp> {
    Some(remove_entry(text, file, b.divisions.get(idx)?))
}

// ---- air wings and production --------------------------------------------------

/// Moves air wing `idx` to `state`.
pub fn set_air_wing_state(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    state: u32,
) -> Option<EditOp> {
    let e = b.air_wings.get(idx)?;
    set_field(text, file, e, kw::AT, Some(&kw::state(state)))
}

pub fn set_air_wing_field(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    key: &str,
    value: Option<&str>,
) -> Option<EditOp> {
    set_field(text, file, b.air_wings.get(idx)?, key, value)
}

pub fn add_air_wing(text: &str, file: &Path, b: &ArmyBlock, wing: &AirWingStart) -> EditOp {
    insert_entry(text, file, b, 2, &kw::air_wing_text(wing, &b.indent))
}

pub fn remove_air_wing(text: &str, file: &Path, b: &ArmyBlock, idx: usize) -> Option<EditOp> {
    Some(remove_entry(text, file, b.air_wings.get(idx)?))
}

pub fn set_production_field(
    text: &str,
    file: &Path,
    b: &ArmyBlock,
    idx: usize,
    key: &str,
    value: Option<&str>,
) -> Option<EditOp> {
    set_field(text, file, b.production.get(idx)?, key, value)
}

pub fn add_production(text: &str, file: &Path, b: &ArmyBlock, line: &ProductionStart) -> EditOp {
    insert_entry(text, file, b, 3, &kw::production_text(line, &b.indent))
}

pub fn remove_production(text: &str, file: &Path, b: &ArmyBlock, idx: usize) -> Option<EditOp> {
    Some(remove_entry(text, file, b.production.get(idx)?))
}

/// Applies a `ReplaceText` to `text` (tests and previews).
pub fn apply_text(text: &str, op: &EditOp) -> String {
    match op {
        EditOp::ReplaceText {
            start,
            end,
            text: t,
            ..
        } => {
            let mut s = text.to_owned();
            s.replace_range(*start as usize..*end as usize, t);
            s
        }
        _ => text.to_owned(),
    }
}
