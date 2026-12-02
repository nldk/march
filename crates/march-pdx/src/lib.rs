//! Paradox script output: a key/value tree plus writers for script and
//! localisation files. Shared by code generation (track C) and game packs.

pub mod patch;
pub mod reader;

use serde::{Deserialize, Serialize};
use std::fmt;

/// Paradox fixed-point number, stored in thousandths (3 decimals).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Fixed(pub i64);

impl Fixed {
    /// Parses `"-12.125"`, `"0.05"`, `"1"`. `None` if malformed or more than 3 decimals.
    pub fn parse(s: &str) -> Option<Fixed> {
        let (neg, digits) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s),
        };
        let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
        let int_ok = !int.is_empty() && int.bytes().all(|b| b.is_ascii_digit());
        let frac_ok = frac.len() <= 3 && frac.bytes().all(|b| b.is_ascii_digit());
        if !int_ok || !frac_ok || (digits.contains('.') && frac.is_empty()) {
            return None;
        }
        let whole: i64 = int.parse().ok()?;
        let thousandths: i64 = format!("{frac:0<3}").parse().ok()?;
        let value = whole.checked_mul(1000)?.checked_add(thousandths)?;
        Some(Fixed(if neg { -value } else { value }))
    }
}

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let (whole, frac) = (abs / 1000, abs % 1000);
        if frac == 0 {
            write!(f, "{sign}{whole}")
        } else {
            let frac = format!("{frac:03}");
            write!(f, "{sign}{whole}.{}", frac.trim_end_matches('0'))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PdxOp {
    Eq,
    Lt,
    Gt,
    Le,
    Ge,
    Ne,
}

impl PdxOp {
    pub fn as_str(self) -> &'static str {
        match self {
            PdxOp::Eq => "=",
            PdxOp::Lt => "<",
            PdxOp::Gt => ">",
            PdxOp::Le => "<=",
            PdxOp::Ge => ">=",
            PdxOp::Ne => "!=",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PdxValue {
    /// Written as-is: `yes`, `GER`, `m.1`, `var:x`.
    Ident(String),
    /// Written quoted and escaped.
    Str(String),
    Int(i64),
    Fixed(Fixed),
    Block(Vec<PdxNode>),
    /// Raw Paradox text, re-indented to the current depth.
    Raw(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PdxNode {
    /// Empty for bare list items and raw text.
    pub key: String,
    pub op: PdxOp,
    pub value: PdxValue,
    /// Written as ` # comment` after the value.
    pub comment: Option<String>,
}

impl PdxNode {
    pub fn new(key: impl Into<String>, value: PdxValue) -> Self {
        PdxNode {
            key: key.into(),
            op: PdxOp::Eq,
            value,
            comment: None,
        }
    }

    /// A list item without key: `{ GER ENG }`.
    pub fn bare(value: PdxValue) -> Self {
        PdxNode {
            key: String::new(),
            op: PdxOp::Eq,
            value,
            comment: None,
        }
    }

    /// Raw Paradox text at this position.
    pub fn raw(text: impl Into<String>) -> Self {
        Self::bare(PdxValue::Raw(text.into()))
    }
}

/// Rewrites a comparison for a game that only supports `supported` operators.
/// Returns the operator to write and whether to wrap the trigger in `NOT = { }`:
/// `>=` → `NOT <`, `<=` → `NOT >`, `!=` → `NOT =`.
pub fn lower_compare(op: PdxOp, supported: &[PdxOp]) -> (PdxOp, bool) {
    if supported.contains(&op) {
        return (op, false);
    }
    match op {
        PdxOp::Ge => (PdxOp::Lt, true),
        PdxOp::Le => (PdxOp::Gt, true),
        PdxOp::Ne => (PdxOp::Eq, true),
        other => (other, false),
    }
}

/// Quotes a string for Paradox script, escaping `"` and `\`.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// Writes nodes as Paradox script: tab indentation, `\n` line endings,
/// trailing newline.
pub fn write_script(nodes: &[PdxNode]) -> String {
    let mut out = String::new();
    for node in nodes {
        write_node(&mut out, node, 0);
    }
    out
}

fn indent(out: &mut String, depth: usize) {
    out.extend(std::iter::repeat_n('\t', depth));
}

/// Number of lines `write_script` writes for `node` (used for source maps).
pub fn line_count(node: &PdxNode) -> usize {
    let comment = node
        .comment
        .as_deref()
        .map_or(0, |c| c.matches('\n').count());
    comment
        + match &node.value {
            PdxValue::Raw(text) => text.lines().count(),
            PdxValue::Block(children) if children.is_empty() => 1,
            PdxValue::Block(children) => 2 + children.iter().map(line_count).sum::<usize>(),
            PdxValue::Ident(s) | PdxValue::Str(s) => 1 + s.matches('\n').count(),
            PdxValue::Int(_) | PdxValue::Fixed(_) => 1,
        }
}

fn write_node(out: &mut String, node: &PdxNode, depth: usize) {
    if let PdxValue::Raw(text) = &node.value {
        for line in text.lines() {
            let line = line.trim_end();
            if !line.is_empty() {
                indent(out, depth);
                out.push_str(line);
            }
            out.push('\n');
        }
        return;
    }
    indent(out, depth);
    if !node.key.is_empty() {
        // A key that can't be written bare is quoted (carrier air wings:
        // `"HMS Furious" = { … }`), unless it is quoted already (the
        // verbatim reader keeps the quotes).
        let k = &node.key;
        let quoted = k.len() >= 2 && k.starts_with('"') && k.ends_with('"');
        let bare = quoted
            || !k
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '"' | '=' | '{' | '}' | '#'));
        if bare {
            out.push_str(&node.key);
        } else {
            out.push_str(&quote(&node.key));
        }
        out.push(' ');
        out.push_str(node.op.as_str());
        out.push(' ');
    }
    match &node.value {
        PdxValue::Ident(s) => out.push_str(s),
        PdxValue::Str(s) => out.push_str(&quote(s)),
        PdxValue::Int(i) => out.push_str(&i.to_string()),
        PdxValue::Fixed(x) => out.push_str(&x.to_string()),
        PdxValue::Block(children) if children.is_empty() => out.push_str("{ }"),
        PdxValue::Block(children) => {
            out.push_str("{\n");
            for child in children {
                write_node(out, child, depth + 1);
            }
            indent(out, depth);
            out.push('}');
        }
        PdxValue::Raw(_) => unreachable!("handled above"),
    }
    if let Some(comment) = &node.comment {
        out.push_str(" # ");
        out.push_str(comment);
    }
    out.push('\n');
}

/// One localisation file for one language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocFile {
    /// `english`, `french`, … (written as `l_<language>:`).
    pub language: String,
    pub entries: Vec<(String, String)>,
}

/// Writes a localisation file: UTF-8 BOM, `l_<language>:` header,
/// ` key:0 "text"` entries; `"` and newlines in text are escaped.
pub fn write_loc(file: &LocFile) -> Vec<u8> {
    let mut text = format!("l_{}:\n", file.language);
    for (key, value) in &file.entries {
        let escaped = value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n");
        text.push_str(&format!(" {key}:0 \"{escaped}\"\n"));
    }
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    bytes
}
