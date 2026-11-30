//! Attribute helpers (contract 1 §4). Unknown attributes (E0106) are reported
//! by the parser.

use crate::checker::{Checker, Conds};
use crate::items::{CondRef, ModId};
use march_syntax::ast::{Attribute, ExprKind, StrLit, StrPart};

pub(crate) fn find_attr<'x>(attrs: &'x [Attribute], name: &str) -> Option<&'x Attribute> {
    attrs.iter().find(|a| a.name.text == name)
}

/// `@if(cond)` and `@debugOnly` as conditions.
pub(crate) fn attr_conds(attrs: &[Attribute], module: ModId) -> Conds<'_> {
    let mut out = Vec::new();
    for a in attrs {
        match a.name.text.as_str() {
            "if" => {
                if let Some(arg) = a.args.first() {
                    out.push(CondRef::Expr(&arg.value, module));
                }
            }
            "debugOnly" => out.push(CondRef::Debug),
            _ => {}
        }
    }
    out
}

/// Text of a string literal without interpolation.
pub(crate) fn plain_text(s: &StrLit) -> Option<String> {
    let mut out = String::new();
    for p in &s.parts {
        match p {
            StrPart::Text(t) => out.push_str(t),
            StrPart::Interp(_) => return None,
        }
    }
    Some(out)
}

/// The first argument as a plain string literal.
pub(crate) fn string_arg(a: &Attribute) -> Option<String> {
    match &a.args.first()?.value.kind {
        ExprKind::Str(s) => plain_text(s),
        _ => None,
    }
}

/// The first argument as an integer literal.
pub(crate) fn int_arg(a: &Attribute) -> Option<i64> {
    match &a.args.first()?.value.kind {
        ExprKind::Int(i) => Some(*i),
        _ => None,
    }
}

/// The first argument as a path: `OldName`, `events.old.Name`, or a string
/// `"OldName"` / `"events.old::Name"` (module path `::` name, for a
/// declaration that moved from another module).
pub(crate) fn path_arg(a: &Attribute) -> Option<Vec<String>> {
    match &a.args.first()?.value.kind {
        ExprKind::Path(p) => Some(p.iter().map(|i| i.text.clone()).collect()),
        ExprKind::Str(s) => {
            let text = plain_text(s)?;
            let (module, name) = match text.rsplit_once("::") {
                Some((m, n)) => (Some(m), n),
                None => (None, text.as_str()),
            };
            let mut parts: Vec<String> = module
                .map(|m| m.split('.').map(str::to_owned).collect())
                .unwrap_or_default();
            parts.push(name.to_owned());
            parts
                .iter()
                .all(|p| !p.is_empty())
                .then_some(parts)
        }
        _ => None,
    }
}

/// `Some(message)` when `@deprecated` is present (empty without a message).
pub(crate) fn deprecated_message(attrs: &[Attribute]) -> Option<String> {
    find_attr(attrs, "deprecated").map(|a| string_arg(a).unwrap_or_default())
}

/// Lint names of `@allow(a, b)` (identifiers or strings).
pub(crate) fn allow_lints(a: &Attribute) -> Vec<String> {
    a.args
        .iter()
        .filter_map(|arg| match &arg.value.kind {
            ExprKind::Path(p) => Some(
                p.iter()
                    .map(|i| i.text.as_str())
                    .collect::<Vec<_>>()
                    .join("."),
            ),
            ExprKind::Str(s) => plain_text(s),
            _ => None,
        })
        .collect()
}

impl Checker<'_> {
    /// Records `@allow(…)` for the checks, covering `span`.
    pub fn record_allow(&mut self, attrs: &[Attribute], span: march_diagnostics::Span) {
        if let Some(a) = find_attr(attrs, "allow") {
            self.check_lint_names(a);
            self.allows.push(march_check::Allow {
                span,
                lints: allow_lints(a),
            });
        }
    }

    /// W1107 for each `@allow` argument that names no lint (by name or code).
    /// Reported once per argument, also when the item is checked again.
    fn check_lint_names(&mut self, a: &Attribute) {
        use march_check::codes::LINT_NAMES;
        for arg in &a.args {
            let name = match &arg.value.kind {
                ExprKind::Path(p) => p
                    .iter()
                    .map(|i| i.text.as_str())
                    .collect::<Vec<_>>()
                    .join("."),
                ExprKind::Str(s) => plain_text(s).unwrap_or_default(),
                _ => String::new(),
            };
            let known = LINT_NAMES.iter().any(|(n, c)| *n == name || *c == name);
            if known || !self.unknown_lints_warned.insert(arg.value.span) {
                continue;
            }
            let names: Vec<String> = LINT_NAMES
                .iter()
                .map(|(n, c)| format!("{n} ({c})"))
                .collect();
            self.diags.push(
                march_diagnostics::Diagnostic::warning(
                    crate::codes::UNKNOWN_LINT,
                    format!("`{name}` is not a lint name; this `@allow` silences nothing"),
                    arg.value.span,
                )
                .with_help(format!("lint names: {}", names.join(", "))),
            );
        }
    }

    /// Whether `@if` / `@debugOnly` on an entry or statement include it.
    /// Conditions see the current locals (class parameters, loop variables).
    pub fn attrs_active(&mut self, cx: &mut crate::ctx::Ctx, attrs: &[Attribute]) -> bool {
        for a in attrs {
            match a.name.text.as_str() {
                "debugOnly" if !self.input.variant.debug => return false,
                "if" => {
                    if let Some(arg) = a.args.first() {
                        let saved = cx.enter_mode(crate::ctx::Mode::Comptime);
                        let b = self.const_bool(cx, &arg.value, "an `@if` condition");
                        cx.leave(saved);
                        if !b {
                            return false;
                        }
                    }
                }
                _ => {}
            }
        }
        true
    }

    /// Evaluates the condition of an `@if(…) { … }` group inside a body.
    pub fn group_active(
        &mut self,
        cx: &mut crate::ctx::Ctx,
        cond: &march_syntax::ast::Expr,
    ) -> bool {
        let saved = cx.enter_mode(crate::ctx::Mode::Comptime);
        let b = self.const_bool(cx, cond, "an `@if` condition");
        cx.leave(saved);
        b
    }
}
