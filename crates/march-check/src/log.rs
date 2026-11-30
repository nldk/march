//! `error.log` translator (spec §9): keeps the game's errors about this
//! mod's generated files and maps them back to `.march` source through the
//! source map (contract 3 §7).
//!
//! Recognised line shapes (after any leading `[…]` groups, e.g.
//! `[13:36:01][1936.01.01.12]: ` or `[13:36:01][persistent.cpp:44]: `):
//!
//! - `Error: "<message>" in file: "<path>" near line: <n>`
//! - `<path>:<n>: <message>`
//! - `<message> in <path> line : <n>`

use crate::UNLOCATED;
use crate::codes::GAME_ERROR;
use march_diagnostics::{Diagnostic, FileId, Span};
use march_project::paths::{SourceMap, SourceMapEntry};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// One error about a file and line.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LogEntry {
    /// As logged, with `\` turned into `/`.
    pub file: String,
    pub line: u32,
    pub message: String,
}

fn strip_prefix_groups(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        let Some(rest) = s.strip_prefix('[') else {
            break;
        };
        match rest.find(']') {
            Some(end) => s = &rest[end + 1..],
            None => break,
        }
    }
    s.trim_start_matches(':').trim()
}

fn leading_number(s: &str) -> Option<u32> {
    let digits: String = s
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn clean_message(m: &str) -> String {
    let m = m.trim();
    let m = ["Error:", "Warning:"]
        .iter()
        .find_map(|p| m.strip_prefix(p))
        .unwrap_or(m)
        .trim();
    let m = m
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .unwrap_or(m);
    m.trim().to_owned()
}

fn looks_like_path(p: &str) -> bool {
    let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
    !p.is_empty() && name.contains('.') && !name.ends_with('.')
}

fn entry(file: &str, line: u32, message: String) -> Option<LogEntry> {
    let file = file.trim().replace('\\', "/");
    looks_like_path(&file).then_some(LogEntry {
        file,
        line,
        message,
    })
}

/// `Error: "…" in file: "path" near line: n`
fn in_file(body: &str) -> Option<LogEntry> {
    let at = body.find(" in file:")?;
    let rest = body[at + " in file:".len()..].trim_start();
    let (path, after) = match rest.strip_prefix('"') {
        Some(r) => r.split_once('"')?,
        None => rest.split_once(" near line")?,
    };
    let line = leading_number(after.split_once("line:")?.1)?;
    entry(path, line, clean_message(&body[..at]))
}

/// `path:n: message`
fn path_colon_line(body: &str) -> Option<LogEntry> {
    for (i, _) in body.match_indices(':') {
        let after = &body[i + 1..];
        let digits = after.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && after[digits..].starts_with(':') {
            let line = after[..digits].parse().ok()?;
            return entry(&body[..i], line, clean_message(&after[digits + 1..]));
        }
    }
    None
}

/// `message in path line : n`
fn in_path_line(body: &str) -> Option<LogEntry> {
    let at = body.rfind(" line")?;
    let line = leading_number(body[at + " line".len()..].trim_start().strip_prefix(':')?)?;
    let head = &body[..at];
    let split = head.rfind(" in ")?;
    entry(&head[split + 4..], line, clean_message(&head[..split]))
}

/// The file, line and message of one `error.log` line, if it names both.
pub fn parse_log_line(line: &str) -> Option<LogEntry> {
    let body = strip_prefix_groups(line);
    in_file(body)
        .or_else(|| path_colon_line(body))
        .or_else(|| in_path_line(body))
}

/// The source-map entry for `out_file:line`: the nearest at or before it.
pub fn lookup<'m>(map: &'m SourceMap, out_file: &str, line: u32) -> Option<&'m SourceMapEntry> {
    map.entries
        .iter()
        .filter(|e| e.out_file == out_file && e.out_line <= line)
        .max_by_key(|e| e.out_line)
}

/// What the translator needs to know about this mod.
pub struct LogTarget<'a> {
    /// This mod's files, relative to the mod folder (forward slashes).
    pub mod_files: &'a BTreeSet<String>,
    pub source_map: &'a SourceMap,
    /// Source-map `src_file` → the id it has in the caller's source database.
    pub file_ids: &'a BTreeMap<String, FileId>,
}

/// The mod file a logged path means: the same relative path, or an
/// absolute path ending in it.
fn our_file<'a>(logged: &str, mod_files: &'a BTreeSet<String>) -> Option<&'a String> {
    mod_files.get(logged).or_else(|| {
        mod_files
            .iter()
            .find(|f| logged.ends_with(&format!("/{f}")))
    })
}

/// W1120 for each distinct log entry about one of this mod's files, in log
/// order, at the `.march` span the source map gives (or [`UNLOCATED`]).
pub fn translate_log(log: &str, target: &LogTarget) -> Vec<Diagnostic> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in log.lines() {
        let Some(entry) = parse_log_line(line) else {
            continue;
        };
        let Some(file) = our_file(&entry.file, target.mod_files) else {
            continue;
        };
        if !seen.insert((file.clone(), entry.line, entry.message.clone())) {
            continue;
        }
        let span = lookup(target.source_map, file, entry.line)
            .and_then(|e| {
                let id = target.file_ids.get(&e.src_file)?;
                Some(Span::new(*id, e.src_start, e.src_end))
            })
            .unwrap_or(UNLOCATED);
        out.push(
            Diagnostic::warning(GAME_ERROR, entry.message, span).with_help(format!(
                "the game reported this in {file} line {}",
                entry.line
            )),
        );
    }
    out
}
