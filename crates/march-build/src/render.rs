//! Terminal rendering of diagnostics: `file:line:col`, the source line and an
//! underline per label, optional ANSI colours.

use crate::source::{SourceDb, SourceFile};
use march_diagnostics::{Diagnostic, Label, Severity};
use std::fmt::Write;

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const BLUE: &str = "\x1b[1;34m";

fn severity_style(s: Severity) -> (&'static str, &'static str) {
    match s {
        Severity::Error => ("error", "\x1b[1;31m"),
        Severity::Warning => ("warning", "\x1b[1;33m"),
        Severity::Note => ("note", "\x1b[1;36m"),
    }
}

struct Paint(bool);

impl Paint {
    fn wrap(&self, style: &str, text: &str) -> String {
        if self.0 {
            format!("{style}{text}{RESET}")
        } else {
            text.to_owned()
        }
    }
}

/// Display width of `s` with tabs as four spaces.
fn width(s: &str) -> usize {
    s.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// Byte slice of `s` snapped back to char boundaries.
fn text_slice(s: &str, mut from: usize, mut to: usize) -> &str {
    while !s.is_char_boundary(from) {
        from -= 1;
    }
    while !s.is_char_boundary(to) {
        to -= 1;
    }
    &s[from..to.max(from)]
}

/// (line number, byte offset of the line start, line text without its break)
fn line_of(file: &SourceFile, offset: u32) -> (u32, usize, &str) {
    let (line, _) = file.lines.line_col(offset);
    let text = &file.text;
    let mut offset = (offset as usize).min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let start = text[..offset].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let end = text[start..]
        .find(['\n', '\r'])
        .map_or(text.len(), |i| start + i);
    (line, start, &text[start..end])
}

struct Group<'a> {
    file: &'a SourceFile,
    line: u32,
    line_start: usize,
    line_text: &'a str,
    labels: Vec<(&'a Label, bool)>,
}

/// One diagnostic, ending with a newline. Labels in files the database does
/// not know are skipped (the message is still shown).
pub fn render(d: &Diagnostic, db: &SourceDb, color: bool) -> String {
    let p = Paint(color);
    let (name, style) = severity_style(d.severity);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}{}",
        p.wrap(style, &format!("{name}[{}]", d.code)),
        p.wrap(BOLD, &format!(": {}", d.message))
    );

    let mut groups: Vec<Group> = Vec::new();
    let labels = std::iter::once((&d.primary, true)).chain(d.secondary.iter().map(|l| (l, false)));
    for (label, primary) in labels {
        let Some(file) = db.get(label.span.file) else {
            continue;
        };
        let (line, line_start, line_text) = line_of(file, label.span.start);
        match groups
            .iter_mut()
            .find(|g| g.file.id == file.id && g.line == line)
        {
            Some(g) => g.labels.push((label, primary)),
            None => groups.push(Group {
                file,
                line,
                line_start,
                line_text,
                labels: vec![(label, primary)],
            }),
        }
    }

    let gutter = groups
        .iter()
        .map(|g| g.line.to_string().len())
        .max()
        .unwrap_or(1);
    let pad = " ".repeat(gutter);
    let bar = p.wrap(BLUE, "|");
    let mut previous_file = None;
    for (i, g) in groups.iter().enumerate() {
        let arrow = if i == 0 { "-->" } else { ":::" };
        if g.file.text.is_empty() {
            // Not a text file (e.g. an asset image): its name is the location.
            let _ = writeln!(out, "{pad}{} {}", p.wrap(BLUE, arrow), g.file.display);
            previous_file = Some(g.file.id);
            continue;
        }
        if previous_file != Some(g.file.id) {
            let (line, col) = g.file.lines.line_col(g.labels[0].0.span.start);

            let _ = writeln!(
                out,
                "{pad}{} {}:{line}:{col}",
                p.wrap(BLUE, arrow),
                g.file.display
            );
            previous_file = Some(g.file.id);
        }
        let _ = writeln!(out, "{pad} {bar}");
        let _ = writeln!(
            out,
            "{} {bar} {}",
            p.wrap(BLUE, &format!("{:>gutter$}", g.line)),
            g.line_text.replace('\t', "    ")
        );
        let line_end = g.line_start + g.line_text.len();
        for (label, primary) in &g.labels {
            let start = (label.span.start as usize).clamp(g.line_start, line_end);
            let end = (label.span.end as usize).clamp(start, line_end);
            let prefix = text_slice(g.line_text, 0, start - g.line_start);
            let marked = text_slice(g.line_text, start - g.line_start, end - g.line_start);
            let (mark, mark_style) = if *primary { ("^", style) } else { ("-", BLUE) };
            let mut underline = mark.repeat(width(marked).max(1));
            if !label.message.is_empty() {
                underline.push(' ');
                underline.push_str(&label.message);
            }
            let _ = writeln!(
                out,
                "{pad} {bar} {}{}",
                " ".repeat(width(prefix)),
                p.wrap(mark_style, &underline)
            );
        }
    }
    if let Some(help) = &d.help {
        let _ = writeln!(
            out,
            "{pad} {} {} {help}",
            p.wrap(BLUE, "="),
            p.wrap(BOLD, "help:")
        );
    }
    out
}

/// Every diagnostic followed by a blank line, then a summary line
/// (`2 errors, 1 warning`) when there is anything to report.
pub fn render_all(diags: &[Diagnostic], db: &SourceDb, color: bool) -> String {
    let mut out = String::new();
    for d in diags {
        out.push_str(&render(d, db, color));
        out.push('\n');
    }
    let count = |s| diags.iter().filter(|d| d.severity == s).count();
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    let mut parts = Vec::new();
    let (errors, warnings) = (count(Severity::Error), count(Severity::Warning));
    if errors > 0 {
        parts.push(plural(errors, "error"));
    }
    if warnings > 0 {
        parts.push(plural(warnings, "warning"));
    }
    if !parts.is_empty() {
        out.push_str(&parts.join(", "));
        out.push('\n');
    }
    out
}
