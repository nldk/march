//! Effect and trigger blocks ↔ rows.
//!
//! [`parse_block`] turns statements text into [`Item`]s; [`print_block`]
//! prints them back. For any input, `print_block(parse_block(t))` is the
//! text `march fmt` prints for `t`: a statement the rows cannot reproduce
//! exactly becomes a [`Row::Code`] holding its canonical text, so nothing
//! is ever lost.

use super::conds::{
    CallArg, Cond, call_args, cond_from_expr, cond_from_expr_in, prefix, print_args,
    print_cond_list,
};
use super::lexicon::Lexicon;
use super::text::{column, comments, dedent, indent_all, newlines};
use march_diagnostics::{FileId, Span};
use march_syntax::ast::*;

/// Effects (statements), triggers (one condition per statement) or
/// modifiers (`name = value` per statement).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Effect,
    Trigger,
    Modifier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropOp {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
}

impl PropOp {
    pub fn as_str(self) -> &'static str {
        match self {
            PropOp::Assign => "=",
            PropOp::Add => "+=",
            PropOp::Sub => "-=",
            PropOp::Mul => "*=",
            PropOp::Div => "/=",
        }
    }
    fn from_ast(op: AssignOp) -> PropOp {
        match op {
            AssignOp::Assign => PropOp::Assign,
            AssignOp::AddAssign => PropOp::Add,
            AssignOp::SubAssign => PropOp::Sub,
            AssignOp::MulAssign => PropOp::Mul,
            AssignOp::DivAssign => PropOp::Div,
        }
    }
}

/// A nested `{ … }` block of a row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Body {
    pub items: Vec<Item>,
    /// Written `{ x }` on one line (kept while it holds one simple row).
    pub one_line: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// `target.name op value` on a pack property: `stability += 5%`.
    Property {
        target: Vec<String>,
        name: String,
        op: PropOp,
        value: String,
    },
    /// `target.name(args)` — a pack effect.
    Call {
        target: Vec<String>,
        name: String,
        args: Vec<CallArg>,
    },
    /// `if (…) { } else if (…) { } else { }`
    If {
        branches: Vec<(Vec<Cond>, Body)>,
        els: Option<Body>,
    },
    /// `for (var in iter where (filter)) { }`
    For {
        var: String,
        iter: String,
        filter: Option<Vec<Cond>>,
        body: Body,
    },
    /// A condition (trigger blocks).
    Cond(Cond),
    /// `name = value` on a pack modifier (modifier blocks).
    Modifier { name: String, value: String },
    /// Anything else, canonical text.
    Code(String),
    /// A `//` or `/* */` comment line.
    Comment(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub row: Row,
    /// A blank line before it (never on the first item).
    pub blank_before: bool,
    /// A comment at the end of its last line.
    pub trailing: Option<String>,
}

impl Item {
    pub fn new(row: Row) -> Item {
        Item {
            row,
            blank_before: false,
            trailing: None,
        }
    }
}

/// Prints items as statement lines (no indentation).
pub fn print_block(items: &[Item]) -> String {
    print_lines(items).join("\n")
}

fn print_lines(items: &[Item]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, it) in items.iter().enumerate() {
        if i > 0 && it.blank_before {
            out.push(String::new());
        }
        let mut lines = print_row(&it.row);
        if let Some(t) = &it.trailing
            && let Some(l) = lines.last_mut()
        {
            l.push(' ');
            l.push_str(t);
        }
        out.extend(lines);
    }
    out
}

/// The lines of one row.
pub fn print_row(row: &Row) -> Vec<String> {
    match row {
        Row::Property {
            target,
            name,
            op,
            value,
        } => vec![format!("{}{name} {} {value}", prefix(target), op.as_str())],
        Row::Call { target, name, args } => {
            vec![format!("{}{name}({})", prefix(target), print_args(args))]
        }
        Row::If { branches, els } => {
            let mut out: Vec<String> = Vec::new();
            for (k, (cond, body)) in branches.iter().enumerate() {
                let kw = if k == 0 { "if" } else { "else if" };
                join_else(
                    &mut out,
                    braces(format!("{kw} ({})", print_cond_list(cond)), body),
                );
            }
            if let Some(b) = els {
                join_else(&mut out, braces("else".into(), b));
            }
            out
        }
        Row::For {
            var,
            iter,
            filter,
            body,
        } => {
            let mut h = format!("for ({var} in {iter}");
            if let Some(f) = filter {
                h.push_str(&format!(" where ({})", print_cond_list(f)));
            }
            h.push(')');
            braces(h, body)
        }
        Row::Cond(c) => vec![super::conds::print_cond(c)],
        Row::Modifier { name, value } => vec![format!("{name} = {value}")],
        Row::Code(t) | Row::Comment(t) => t.split('\n').map(str::to_owned).collect(),
    }
}

fn braces(header: String, body: &Body) -> Vec<String> {
    if body.items.is_empty() {
        return vec![format!("{header} {{}}")];
    }
    let inner = print_lines(&body.items);
    // A one-line `/* … */` after the value (a picked name) keeps it one line,
    // as `march fmt` does.
    let inline_comment = |t: &String| t.starts_with("/*") && !t.contains('\n');
    let simple = body.items.len() == 1
        && body.items[0].trailing.as_ref().is_none_or(inline_comment)
        && !matches!(body.items[0].row, Row::Comment(_));
    if body.one_line && simple && inner.len() == 1 {
        return vec![format!("{header} {{ {} }}", inner[0])];
    }
    let mut out = vec![format!("{header} {{")];
    out.extend(
        inner
            .into_iter()
            .map(|l| if l.is_empty() { l } else { format!("    {l}") }),
    );
    out.push("}".into());
    out
}

fn join_else(out: &mut Vec<String>, next: Vec<String>) {
    match out.pop() {
        None => out.extend(next),
        Some(last) => {
            let mut next = next.into_iter();
            out.push(format!("{last} {}", next.next().unwrap_or_default()));
            out.extend(next);
        }
    }
}

/// Canonical text of statements and their tree (`None`: syntax errors).
fn canonical(text: &str) -> Option<(String, Block)> {
    let wrapper = format!(
        "effect __studio() {{\n{}\n}}\n",
        indent_all(text.trim_matches('\n'), "    ")
    );
    let canon = march_syntax::format(&wrapper).ok()?;
    let (file, _) = march_syntax::parse(FileId(0), &canon);
    let ItemKind::Function(f) = &file.items.first()?.kind else {
        return None;
    };
    let body = f.body.clone();
    Some((canon, body))
}

/// The canonical form of statements text (the input when it does not parse).
pub fn canonical_block(text: &str) -> String {
    match canonical(text) {
        Some((canon, body)) => block_text(&canon, body.span),
        None => text.to_owned(),
    }
}

fn block_text(canon: &str, span: Span) -> String {
    super::source::block_inner(canon, span)
}

/// `true` when the statements text parses.
pub fn parses(text: &str) -> Result<(), String> {
    let wrapper = format!("effect __studio() {{\n{text}\n}}\n");
    let (_, diags) = march_syntax::parse(FileId(0), &wrapper);
    match diags
        .iter()
        .find(|d| d.severity == march_diagnostics::Severity::Error)
    {
        Some(d) => Err(d.message.clone()),
        None => Ok(()),
    }
}

/// Rows of statements text. Text with syntax errors is one code row.
pub fn parse_block(text: &str, mode: Mode, lex: &Lexicon) -> Vec<Item> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let Some((canon, body)) = canonical(text) else {
        return vec![Item::new(Row::Code(text.trim_matches('\n').to_owned()))];
    };
    let cx = Walk {
        src: &canon,
        comments: comments(&canon),
        mode,
        lex,
    };
    cx.items(
        &body.stmts,
        body.span.start as usize + 1,
        body.span.end as usize - 1,
    )
}

struct Walk<'a> {
    src: &'a str,
    comments: Vec<Span>,
    mode: Mode,
    lex: &'a Lexicon,
}

impl Walk<'_> {
    fn slice(&self, s: Span) -> &str {
        &self.src[s.start as usize..s.end as usize]
    }

    fn comments_in(&self, a: usize, b: usize) -> Vec<Span> {
        self.comments
            .iter()
            .filter(|c| c.start as usize >= a && (c.end as usize) <= b)
            .copied()
            .collect()
    }

    fn items(&self, stmts: &[Stmt], start: usize, end: usize) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        let mut prev = start;
        for (k, s) in stmts.iter().enumerate() {
            let s_start = s.span.start as usize;
            self.gap(&mut out, &mut prev, s_start);
            let blank = !out.is_empty() && newlines(&self.src[prev..s_start]) >= 2;
            let mut item = Item {
                row: self.row(s),
                blank_before: blank,
                trailing: None,
            };
            prev = s.span.end as usize;
            let limit = stmts.get(k + 1).map_or(end, |n| n.span.start as usize);
            if let Some(c) = self.comments_in(prev, limit).first()
                && newlines(&self.src[prev..c.start as usize]) == 0
            {
                item.trailing = Some(self.slice(*c).trim_end().to_owned());
                prev = c.end as usize;
            }
            out.push(item);
        }
        self.gap(&mut out, &mut prev, end);
        out
    }

    fn gap(&self, out: &mut Vec<Item>, prev: &mut usize, until: usize) {
        for c in self.comments_in(*prev, until) {
            let blank = !out.is_empty() && newlines(&self.src[*prev..c.start as usize]) >= 2;
            let mut it = Item::new(Row::Comment(self.slice(c).trim_end().to_owned()));
            it.blank_before = blank;
            out.push(it);
            *prev = c.end as usize;
        }
    }

    fn body(&self, b: &Block) -> Body {
        let (open, close) = (b.span.start as usize, b.span.end as usize - 1);
        Body {
            items: self.items(&b.stmts, open + 1, close),
            one_line: !self.src[open..close].contains('\n'),
        }
    }

    fn row(&self, s: &Stmt) -> Row {
        let text = dedent(self.slice(s.span), column(self.src, s.span.start as usize));
        let code = || Row::Code(text.clone());
        // Comments inside the statement are kept only as name comments
        // after values (`f(State(6) /* Flanders */)`); any other makes the
        // printed row differ from the text, so it stays code (checked below).
        if !s.attrs.is_empty() {
            return code();
        }
        let path = |e: &Expr| match &e.kind {
            ExprKind::Path(p) => {
                let mut v: Vec<String> = p.iter().map(|i| i.text.clone()).collect();
                let last = v.pop()?;
                Some((v, last))
            }
            _ => None,
        };
        let row = match (&s.kind, self.mode) {
            (StmtKind::Expr(e), Mode::Trigger) => Row::Cond(cond_from_expr(self.src, e, self.lex)),
            (
                StmtKind::Assign {
                    target,
                    op: AssignOp::Assign,
                    value,
                },
                Mode::Modifier,
            ) => match path(target) {
                Some((t, name)) if t.is_empty() && self.lex.is_modifier(&name) => Row::Modifier {
                    name,
                    value: self.slice(value.span).to_owned(),
                },
                _ => return code(),
            },
            (StmtKind::Assign { target, op, value }, Mode::Effect) => match path(target) {
                Some((target, name)) if self.lex.is_property(&name) => Row::Property {
                    target,
                    name,
                    op: PropOp::from_ast(*op),
                    value: self.slice(value.span).to_owned(),
                },
                _ => return code(),
            },
            (StmtKind::Expr(e), Mode::Effect) => match &e.kind {
                ExprKind::Call { callee, args } => {
                    match (path(callee), call_args(self.src, args, e.span.end as usize)) {
                        (Some((target, name)), Some(args)) if self.lex.is_effect(&name) => {
                            Row::Call { target, name, args }
                        }
                        _ => return code(),
                    }
                }
                _ => return code(),
            },
            (StmtKind::If { branches, els }, _) => Row::If {
                branches: branches
                    .iter()
                    .map(|(c, b)| (self.cond_list_in(c, b.span.start as usize), self.body(b)))
                    .collect(),
                els: els.as_ref().map(|b| self.body(b)),
            },
            (
                StmtKind::For {
                    var,
                    iter,
                    filter,
                    body,
                },
                Mode::Effect,
            ) => match path(iter) {
                Some((t, name)) if t.is_empty() && self.lex.is_iterator(&name) => Row::For {
                    var: var.text.clone(),
                    iter: name,
                    filter: filter
                        .as_ref()
                        .map(|f| self.cond_list_in(f, body.span.start as usize)),
                    body: self.body(body),
                },
                _ => return code(),
            },
            _ => return code(),
        };
        if print_row(&row).join("\n") != text {
            return code();
        }
        row
    }

    /// Conditions of `e`, which may end with a name comment before `limit`.
    fn cond_list_in(&self, e: &Expr, limit: usize) -> Vec<Cond> {
        match cond_from_expr_in(self.src, e, self.lex, limit) {
            Cond::Group {
                op: super::conds::Logic::And,
                items,
                parens: false,
            } => items,
            c => vec![c],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex() -> Lexicon {
        let data = march_gamepack::data::PackData::from_toml(
            r#"
[[effect]]
game_name = "add_ideas"
scopes = []
[[effect]]
game_name = "country_event"
march_name = "fire"
scopes = []
[[property]]
name = "stability"
scope = "Country"
effect = "add_stability"
trigger = "has_stability"
kinds = ["add_assign", "compare"]
[[property]]
name = "politicalPower"
scope = "Country"
effect = "add_political_power"
kinds = ["add_assign"]
[[property]]
name = "civilianFactories"
scope = "State"
effect = "add_building_construction"
kinds = ["add_assign"]
[[iterator]]
march_name = "ownedStates"
from_scope = "Country"
to_scope = "State"
effect_form = "every_owned_state"
"#,
        )
        .unwrap();
        Lexicon::new(&data)
    }

    fn round_trip(t: &str, mode: Mode) -> Vec<Item> {
        let items = parse_block(t, mode, &lex());
        assert_eq!(print_block(&items), t, "{items:#?}");
        items
    }

    #[test]
    fn if_chain_round_trips() {
        let t = "if (stability < 20%) {\n    stability += 10%\n} else if (stability < 40%) {\n    stability += 5%\n} else {\n    politicalPower += 25\n}";
        let items = round_trip(t, Mode::Effect);
        assert!(matches!(&items[0].row, Row::If { branches, els: Some(_) } if branches.len() == 2));
    }

    #[test]
    fn unknown_statements_become_code_rows() {
        let t = "let x = 5\npolitical += 1\nparadox { add_ideas = x }\noldHelper()\n@if(debug) { politicalPower += 1000 }\nfire(E, delay: 30 days)";
        let items = round_trip(t, Mode::Effect);
        let kinds: Vec<bool> = items
            .iter()
            .map(|i| matches!(i.row, Row::Code(_)))
            .collect();
        assert_eq!(kinds, vec![true, true, true, true, true, false]);
    }

    #[test]
    fn rows_keep_comments_and_blank_lines() {
        let t = "// first\npoliticalPower += 1 // why\n\n/* block */\ncapital.civilianFactories += 2\nfor (s in ownedStates where (s.civilianFactories > 1)) { s.civilianFactories += 1 }";
        let items = round_trip(t, Mode::Effect);
        assert!(matches!(items[0].row, Row::Comment(_)));
        assert_eq!(items[1].trailing.as_deref(), Some("// why"));
        assert!(items[2].blank_before);
        assert!(matches!(&items[3].row, Row::Property { target, .. } if target == &["capital"]));
        assert!(matches!(&items[4].row, Row::For { body, .. } if body.one_line));
    }

    #[test]
    fn non_canonical_input_prints_canonically() {
        let items = parse_block(
            "politicalPower+=1\n\n\n\nstability   -= 2%",
            Mode::Effect,
            &lex(),
        );
        assert_eq!(
            print_block(&items),
            "politicalPower += 1\n\nstability -= 2%"
        );
    }

    #[test]
    fn broken_text_is_one_code_row() {
        let items = parse_block("politicalPower += ", Mode::Effect, &lex());
        assert_eq!(
            items,
            vec![Item::new(Row::Code("politicalPower += ".into()))]
        );
    }

    #[test]
    fn editing_a_row_keeps_code_rows() {
        let t = "let x = paradox { a = b }\npoliticalPower += 1";
        let mut items = parse_block(t, Mode::Effect, &lex());
        if let Row::Property { value, .. } = &mut items[1].row {
            *value = "50".into();
        }
        assert_eq!(
            print_block(&items),
            "let x = paradox { a = b }\npoliticalPower += 50"
        );
    }
}
