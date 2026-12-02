//! Condition rows: a condition expression ↔ a list of [`Cond`]s, and
//! `refs` clauses ↔ reference chips ([`RefsModel`]).
//!
//! Every parsed condition prints back to exactly its canonical text;
//! anything that would not is a [`Cond::Code`] with that text.

use super::lexicon::Lexicon;
use super::text::is_wrapped;
use march_diagnostics::FileId;
use march_syntax::ast::*;

/// A call argument: `name: value` or a positional value (texts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallArg {
    pub name: Option<String>,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logic {
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub const ALL: [CmpOp; 6] = [
        CmpOp::Lt,
        CmpOp::Le,
        CmpOp::Gt,
        CmpOp::Ge,
        CmpOp::Eq,
        CmpOp::Ne,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
        }
    }
    /// Words for the row ("below", "at least" …).
    pub fn words(self) -> &'static str {
        match self {
            CmpOp::Eq => "is",
            CmpOp::Ne => "is not",
            CmpOp::Lt => "below",
            CmpOp::Le => "at most",
            CmpOp::Gt => "above",
            CmpOp::Ge => "at least",
        }
    }
    fn from_binary(op: BinaryOp) -> Option<CmpOp> {
        Some(match op {
            BinaryOp::Eq => CmpOp::Eq,
            BinaryOp::Ne => CmpOp::Ne,
            BinaryOp::Lt => CmpOp::Lt,
            BinaryOp::Le => CmpOp::Le,
            BinaryOp::Gt => CmpOp::Gt,
            BinaryOp::Ge => CmpOp::Ge,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cond {
    /// `target.name op value` on a property or game value.
    Compare {
        target: Vec<String>,
        name: String,
        op: CmpOp,
        value: String,
    },
    /// `target.name` — a yes/no property.
    Flag { target: Vec<String>, name: String },
    /// `target.name(args)` — a trigger.
    Call {
        target: Vec<String>,
        name: String,
        args: Vec<CallArg>,
    },
    /// `from.controller == root`: two scopes are (not) the same; the right
    /// side is a scope path or an object literal (`BEL`, `State(6)`, with
    /// its name comment).
    SameScope {
        left: Vec<String>,
        op: CmpOp,
        right: String,
    },
    /// `!x`
    Not(Box<Cond>),
    /// `a && b`, `a || b`; `parens`: written inside `( )`.
    Group {
        op: Logic,
        items: Vec<Cond>,
        parens: bool,
    },
    /// Anything else, as written.
    Code(String),
}

pub(crate) fn prefix(target: &[String]) -> String {
    target.iter().map(|t| format!("{t}.")).collect()
}

pub(crate) fn print_args(args: &[CallArg]) -> String {
    args.iter()
        .map(|a| match &a.name {
            Some(n) => format!("{n}: {}", a.value),
            None => a.value.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn needs_parens_in(c: &Cond, parent: Option<Logic>) -> bool {
    match c {
        Cond::Group {
            op, parens: false, ..
        } => match parent {
            // `a || b` inside `&&` or `!` needs parens; `a && b` inside `||` not.
            Some(Logic::And) => *op == Logic::Or,
            Some(Logic::Or) => false,
            None => true,
        },
        _ => false,
    }
}

/// Text of one condition as written (no parentheses added).
pub fn print_cond(c: &Cond) -> String {
    render(c)
}

/// Text of `c` inside `parent` (`None`: after `!`), with the parentheses
/// precedence needs.
fn print_in(c: &Cond, parent: Option<Logic>) -> String {
    let text = render(c);
    if needs_parens_in(c, parent) {
        format!("({text})")
    } else {
        text
    }
}

fn render(c: &Cond) -> String {
    match c {
        Cond::Compare {
            target,
            name,
            op,
            value,
        } => format!("{}{name} {} {value}", prefix(target), op.as_str()),
        Cond::Flag { target, name } => format!("{}{name}", prefix(target)),
        Cond::SameScope { left, op, right } => {
            format!("{} {} {right}", left.join("."), op.as_str())
        }
        Cond::Call { target, name, args } => {
            format!("{}{name}({})", prefix(target), print_args(args))
        }
        Cond::Not(inner) => match &**inner {
            Cond::Code(t) if !is_atomic_code(t) => format!("!({t})"),
            Cond::Compare { .. } | Cond::SameScope { .. } => format!("!({})", render(inner)),
            _ => format!("!{}", print_in(inner, None)),
        },
        Cond::Group { op, items, parens } => {
            let sep = match op {
                Logic::And => " && ",
                Logic::Or => " || ",
            };
            let inner = items
                .iter()
                .map(|i| print_in(i, Some(*op)))
                .collect::<Vec<_>>()
                .join(sep);
            if *parens { format!("({inner})") } else { inner }
        }
        Cond::Code(t) => t.clone(),
    }
}

/// Code text that `!` can prefix without parentheses.
fn is_atomic_code(t: &str) -> bool {
    is_wrapped(t) || !t.contains([' ', '&', '|'])
}

/// A list of conditions joined with `&&` (a clause's expression).
pub fn print_cond_list(conds: &[Cond]) -> String {
    if conds.len() == 1 {
        return print_in(&conds[0], Some(Logic::Or));
    }
    conds
        .iter()
        .map(|c| match c {
            Cond::Code(t) if t.contains("||") && !is_wrapped(t) => format!("({t})"),
            _ => print_in(c, Some(Logic::And)),
        })
        .collect::<Vec<_>>()
        .join(" && ")
}

fn path_parts(e: &Expr) -> Option<(Vec<String>, String)> {
    match &e.kind {
        ExprKind::Path(p) => {
            let mut v: Vec<String> = p.iter().map(|i| i.text.clone()).collect();
            let last = v.pop()?;
            Some((v, last))
        }
        _ => None,
    }
}

/// `a.b.c` where every part is a scope word (`from.controller`).
fn scope_path(e: &Expr, lex: &Lexicon) -> Option<Vec<String>> {
    let ExprKind::Path(p) = &e.kind else {
        return None;
    };
    let parts: Vec<String> = p.iter().map(|i| i.text.clone()).collect();
    parts.iter().all(|s| lex.is_scope_word(s)).then_some(parts)
}

/// A country tag (`BEL`, `D01`).
pub fn is_tag(s: &str) -> bool {
    s.len() == 3
        && s.starts_with(|c: char| c.is_ascii_uppercase())
        && s.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// The right side of a scope comparison: a scope path, a tag, or
/// `State(n)` / `Province(n)`, with a name comment after it.
fn scope_value(src: &str, e: &Expr, lex: &Lexicon, limit: usize) -> Option<String> {
    let ok = match &e.kind {
        ExprKind::Path(p) => scope_path(e, lex).is_some() || (p.len() == 1 && is_tag(&p[0].text)),
        ExprKind::Call { callee, args } => {
            matches!(&callee.kind, ExprKind::Path(p)
                if p.len() == 1 && matches!(p[0].text.as_str(), "State" | "Province"))
                && args.len() == 1
                && args[0].name.is_none()
                && matches!(args[0].value.kind, ExprKind::Int(_))
        }
        _ => false,
    };
    ok.then(|| src[e.span.start as usize..value_end(src, e.span.end as usize, limit)].to_owned())
}

/// End of a value ending at `end`, with a one-line `/* … */` written
/// right after it (a name the map picker wrote: `State(6) /* Flanders */`)
/// when that comment ends before `limit`.
pub fn value_end(src: &str, end: usize, limit: usize) -> usize {
    let Some(rest) = src.get(end..limit.max(end)) else {
        return end;
    };
    let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let Some(body) = rest[gap..].strip_prefix("/*") else {
        return end;
    };
    match body.find("*/") {
        Some(i) if !body[..i].contains(['\n', '\r']) => end + gap + 2 + i + 2,
        _ => end,
    }
}

/// The arguments of a call ending at `call_end`; each value includes a
/// name comment right after it ([`value_end`]).
pub(crate) fn call_args(src: &str, args: &[Arg], call_end: usize) -> Option<Vec<CallArg>> {
    args.iter()
        .map(|a| {
            let end = value_end(src, a.value.span.end as usize, call_end);
            let v = &src[a.value.span.start as usize..end];
            if matches!(a.value.kind, ExprKind::Raw(_)) || v.contains('\n') {
                return None;
            }
            Some(CallArg {
                name: a.name.as_ref().map(|n| n.text.clone()),
                value: v.to_owned(),
            })
        })
        .collect()
}

/// Parses one condition expression of canonical text `src`.
pub fn cond_from_expr(src: &str, e: &Expr, lex: &Lexicon) -> Cond {
    cond_from_expr_in(src, e, lex, e.span.end as usize)
}

/// [`cond_from_expr`] where the text up to `limit` may still belong to
/// the condition (a name comment after its value, before `&&` or `)`).
pub(crate) fn cond_from_expr_in(src: &str, e: &Expr, lex: &Lexicon, limit: usize) -> Cond {
    let end = value_end(src, e.span.end as usize, limit);
    let text = &src[e.span.start as usize..end];
    let code = || Cond::Code(text.to_owned());
    let wrapped = is_wrapped(text);
    let c = match &e.kind {
        ExprKind::Binary {
            op: op @ (BinaryOp::And | BinaryOp::Or),
            ..
        } => {
            let logic = if *op == BinaryOp::And {
                Logic::And
            } else {
                Logic::Or
            };
            let mut items = Vec::new();
            flatten(src, e, *op, lex, &mut items, true, limit);
            Cond::Group {
                op: logic,
                items,
                parens: wrapped,
            }
        }
        _ if wrapped => return code(),
        ExprKind::Unary {
            op: UnaryOp::Not,
            operand,
        } => Cond::Not(Box::new(cond_from_expr_in(src, operand, lex, limit))),
        ExprKind::Binary { op, lhs, rhs } => match (CmpOp::from_binary(*op), path_parts(lhs)) {
            (Some(op), Some((target, name))) if lex.is_readable(&name) => Cond::Compare {
                target,
                name,
                op,
                value: src[rhs.span.start as usize..value_end(src, rhs.span.end as usize, limit)]
                    .to_owned(),
            },
            (Some(op @ (CmpOp::Eq | CmpOp::Ne)), _) => {
                match (scope_path(lhs, lex), scope_value(src, rhs, lex, limit)) {
                    (Some(left), Some(right)) => Cond::SameScope { left, op, right },
                    _ => return code(),
                }
            }
            _ => return code(),
        },
        ExprKind::Path(_) => match path_parts(e) {
            Some((target, name)) if lex.is_bool_property(&name) => Cond::Flag { target, name },
            _ => return code(),
        },
        ExprKind::Call { callee, args } => {
            match (
                path_parts(callee),
                call_args(src, args, e.span.end as usize),
            ) {
                (Some((target, name)), Some(args)) if lex.is_trigger(&name) => {
                    Cond::Call { target, name, args }
                }
                _ => return code(),
            }
        }
        _ => return code(),
    };
    if render(&c) != text {
        return code();
    }
    c
}

fn flatten(
    src: &str,
    e: &Expr,
    op: BinaryOp,
    lex: &Lexicon,
    out: &mut Vec<Cond>,
    top: bool,
    limit: usize,
) {
    let end = value_end(src, e.span.end as usize, limit);
    let text = &src[e.span.start as usize..end];
    match &e.kind {
        ExprKind::Binary { op: o, lhs, rhs } if *o == op && (top || !is_wrapped(text)) => {
            flatten(src, lhs, op, lex, out, false, rhs.span.start as usize);
            flatten(src, rhs, op, lex, out, false, limit);
        }
        _ => out.push(cond_from_expr_in(src, e, lex, limit)),
    }
}

/// Canonical form of a condition expression and its parsed tree.
fn canonical_expr(text: &str) -> Option<(String, Expr)> {
    let wrapper = format!("effect __studio() {{\n    if ({text}) {{}}\n}}\n");
    let canon = march_syntax::format(&wrapper).ok()?;
    let (file, _) = march_syntax::parse(FileId(0), &canon);
    let ItemKind::Function(f) = &file.items.first()?.kind else {
        return None;
    };
    let StmtKind::If { branches, .. } = &f.body.stmts.first()?.kind else {
        return None;
    };
    Some((canon.clone(), branches.first()?.0.clone()))
}

/// The conditions of a clause expression: its top-level `&&` operands.
/// A text that does not parse is one code condition.
pub fn parse_cond_list(text: &str, lex: &Lexicon) -> Vec<Cond> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let Some((src, e)) = canonical_expr(text) else {
        return vec![Cond::Code(text.to_owned())];
    };
    // Up to the `)` of the wrapper's `if (…)`: a name comment may end it.
    let end = value_end(&src, e.span.end as usize, src.len());
    let whole = &src[e.span.start as usize..end];
    let list = match cond_from_expr_in(&src, &e, lex, src.len()) {
        Cond::Group {
            op: Logic::And,
            items,
            parens: false,
        } => items,
        c => vec![c],
    };
    if print_cond_list(&list) != whole {
        return vec![Cond::Code(whole.to_owned())];
    }
    list
}

/// The canonical text of a condition expression (or the input).
pub fn canonical_cond(text: &str) -> String {
    match canonical_expr(text.trim()) {
        Some((src, e)) => src[e.span.start as usize..e.span.end as usize].to_owned(),
        None => text.trim().to_owned(),
    }
}

/// A `refs` clause: AND of OR groups of reference names
/// (`requires (A && (B || C))` → `[[A], [B, C]]`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefsModel {
    pub groups: Vec<Vec<String>>,
}

impl RefsModel {
    pub fn print(&self) -> String {
        let groups: Vec<&Vec<String>> = self.groups.iter().filter(|g| !g.is_empty()).collect();
        if groups.len() == 1 {
            return groups[0].join(" || ");
        }
        groups
            .iter()
            .map(|g| {
                if g.len() == 1 {
                    g[0].clone()
                } else {
                    format!("({})", g.join(" || "))
                }
            })
            .collect::<Vec<_>>()
            .join(" && ")
    }

    pub fn is_empty(&self) -> bool {
        self.groups.iter().all(|g| g.is_empty())
    }

    /// Parses a `refs` clause; `None` when it is not AND-of-OR of names
    /// or would not print back the same.
    pub fn parse(text: &str) -> Option<RefsModel> {
        let (src, e) = canonical_expr(text.trim())?;
        let whole = &src[e.span.start as usize..e.span.end as usize];
        fn names(e: &Expr, out: &mut Vec<String>) -> Option<()> {
            match &e.kind {
                ExprKind::Path(p) if p.len() == 1 => {
                    out.push(p[0].text.clone());
                    Some(())
                }
                ExprKind::Binary {
                    op: BinaryOp::Or,
                    lhs,
                    rhs,
                } => {
                    names(lhs, out)?;
                    names(rhs, out)
                }
                _ => None,
            }
        }
        fn ands(e: &Expr, out: &mut Vec<Vec<String>>) -> Option<()> {
            match &e.kind {
                ExprKind::Binary {
                    op: BinaryOp::And,
                    lhs,
                    rhs,
                } => {
                    ands(lhs, out)?;
                    ands(rhs, out)
                }
                _ => {
                    let mut g = Vec::new();
                    names(e, &mut g)?;
                    out.push(g);
                    Some(())
                }
            }
        }
        let mut groups = Vec::new();
        ands(&e, &mut groups)?;
        let m = RefsModel { groups };
        (m.print() == whole).then_some(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex() -> Lexicon {
        let data = march_gamepack::data::PackData::from_toml(
            r#"
[[trigger]]
game_name = "has_country_flag"
march_name = "hasFlag"
scopes = []
[[trigger]]
game_name = "has_stability"
scopes = []
[[property]]
name = "stability"
scope = "Country"
trigger = "has_stability"
kinds = ["compare"]
[[property]]
name = "atWar"
scope = "Country"
trigger = "has_war"
kinds = ["bool_property"]
[[property]]
name = "government"
scope = "Country"
trigger = "has_government"
kinds = ["equals"]
"#,
        )
        .unwrap();
        Lexicon::new(&data)
    }

    #[test]
    fn conditions_round_trip_with_parens() {
        let lex = lex();
        for t in [
            "!atWar && (government == Democratic || stability < 30%)",
            "(atWar && stability > 5%) || hasFlag(x)",
            "!(atWar || hasFlag(x))",
            "stability < 20%",
            "!atWar",
            "capital.isCoastal",
            "(stability < 20%)",
            "a + 1 > 2 && hasFlag(y)",
            "atWar || stability < 10% && hasFlag(z)",
        ] {
            let conds = parse_cond_list(t, &lex);
            assert_eq!(print_cond_list(&conds), t, "{conds:?}");
        }
        let c = parse_cond_list(
            "!atWar && (government == Democratic || stability < 30%)",
            &lex,
        );
        assert_eq!(c.len(), 2);
        assert!(matches!(&c[0], Cond::Not(f) if matches!(**f, Cond::Flag { .. })));
        assert!(
            matches!(&c[1], Cond::Group { op: Logic::Or, parens: true, items } if items.len() == 2)
        );
    }

    #[test]
    fn adding_to_an_or_keeps_meaning() {
        let lex = lex();
        let mut c = parse_cond_list("atWar || stability < 10%", &lex);
        c.push(Cond::Flag {
            target: vec![],
            name: "atWar".into(),
        });
        assert_eq!(print_cond_list(&c), "(atWar || stability < 10%) && atWar");
    }

    #[test]
    fn refs_round_trip() {
        for t in [
            "Industry",
            "Factories || Neutrality",
            "A && (B || C)",
            "A && B",
        ] {
            let m = RefsModel::parse(t).unwrap();
            assert_eq!(m.print(), t);
        }
        assert_eq!(
            RefsModel::parse("A && (B || C)").unwrap().groups,
            vec![vec!["A".to_string()], vec!["B".into(), "C".into()]]
        );
        assert!(RefsModel::parse("!A").is_none());
        assert!(RefsModel::parse("A || (B && C)").is_none());
    }
}
