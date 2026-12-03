//! Expressions (contract 1 §10): Pratt parser over the precedence table.

use march_diagnostics::Diagnostic;

use super::{PResult, Parser};
use crate::ast::{Arg, BinaryOp, DurationUnit, Expr, ExprKind, Ident, RawBlock, TypeExpr, UnaryOp};
use crate::lexer::{Keyword, TokenKind};

fn binop(k: &TokenKind) -> Option<(BinaryOp, u8)> {
    use TokenKind as T;
    Some(match k {
        T::OrOr => (BinaryOp::Or, 1),
        T::AndAnd => (BinaryOp::And, 2),
        T::EqEq => (BinaryOp::Eq, 3),
        T::Ne => (BinaryOp::Ne, 3),
        T::Lt => (BinaryOp::Lt, 3),
        T::Le => (BinaryOp::Le, 3),
        T::Gt => (BinaryOp::Gt, 3),
        T::Ge => (BinaryOp::Ge, 3),
        T::Plus => (BinaryOp::Add, 4),
        T::Minus => (BinaryOp::Sub, 4),
        T::Star => (BinaryOp::Mul, 5),
        T::Slash => (BinaryOp::Div, 5),
        _ => return None,
    })
}

pub(crate) fn duration_unit(w: &str) -> Option<DurationUnit> {
    Some(match w {
        "day" | "days" => DurationUnit::Days,
        "week" | "weeks" => DurationUnit::Weeks,
        "month" | "months" => DurationUnit::Months,
        "year" | "years" => DurationUnit::Years,
        _ => return None,
    })
}

const COMPARE: u8 = 3;

impl Parser<'_> {
    pub(super) fn expr(&mut self) -> PResult<Expr> {
        self.nested(|p| p.binary(1))
    }

    fn binary(&mut self, min: u8) -> PResult<Expr> {
        let mut lhs = self.unary()?;
        while let Some((op, prec)) = binop(self.peek()) {
            if prec < min {
                break;
            }
            // Only `&&` / `||` continue an expression on the next line (§2.8 rule 3).
            if self.nl_before() && !matches!(op, BinaryOp::And | BinaryOp::Or) {
                break;
            }
            self.bump();
            let rhs = self.binary(prec + 1)?;
            let span = lhs.span.join(rhs.span);
            lhs = Expr {
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            };
            if prec == COMPARE
                && matches!(binop(self.peek()), Some((_, COMPARE)))
                && !self.nl_before()
            {
                let span = self.tok().span;
                self.diags.push(
                    Diagnostic::error("E0102", "comparison operators cannot be chained", span)
                        .with_help("split it: `a < b && b < c`"),
                );
            }
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> PResult<Expr> {
        let op = match self.peek() {
            TokenKind::Bang => UnaryOp::Not,
            TokenKind::Minus => UnaryOp::Neg,
            // `+50%`, `+5`, `+1.5`: written as the game and Studio show
            // modifier values; the literal itself (no unary plus elsewhere).
            TokenKind::Plus
                if matches!(
                    self.nth(1).kind,
                    TokenKind::Int(_) | TokenKind::Decimal(_) | TokenKind::Percent(_)
                ) =>
            {
                let start = self.bump().span.start;
                let mut e = self.duration()?;
                e.span = self.span_from(start);
                return Ok(e);
            }
            _ => return self.duration(),
        };
        let start = self.bump().span.start;
        let operand = self.nested(|p| p.unary())?;
        Ok(Expr {
            span: self.span_from(start),
            kind: ExprKind::Unary {
                op,
                operand: Box::new(operand),
            },
        })
    }

    fn duration(&mut self) -> PResult<Expr> {
        let e = self.postfix()?;
        if let TokenKind::Ident(w) = self.peek()
            && let Some(unit) = duration_unit(w)
            && self.same_line(0)
        {
            self.bump();
            let span = self.span_from(e.span.start);
            return Ok(Expr {
                kind: ExprKind::Duration {
                    amount: Box::new(e),
                    unit,
                },
                span,
            });
        }
        Ok(e)
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                TokenKind::Dot => {
                    self.bump();
                    let name = self.ident()?;
                    let span = e.span.join(name.span);
                    let parenthesised = self.is_parenthesised(&e);
                    e = match e.kind {
                        ExprKind::Path(mut p) if !parenthesised => {
                            p.push(name);
                            Expr {
                                kind: ExprKind::Path(p),
                                span,
                            }
                        }
                        kind => Expr {
                            kind: ExprKind::Field {
                                base: Box::new(Expr { kind, span: e.span }),
                                field: name,
                            },
                            span,
                        },
                    };
                }
                TokenKind::LParen if self.same_line(0) => {
                    let args = self.call_args()?;
                    let span = self.span_from(e.span.start);
                    e = Expr {
                        kind: ExprKind::Call {
                            callee: Box::new(e),
                            args,
                        },
                        span,
                    };
                }
                TokenKind::LBracket if self.same_line(0) => {
                    self.bump();
                    let index = self.in_parens(|p| p.expr())?;
                    self.expect(TokenKind::RBracket)?;
                    let span = self.span_from(e.span.start);
                    e = Expr {
                        kind: ExprKind::Index {
                            base: Box::new(e),
                            index: Box::new(index),
                        },
                        span,
                    };
                }
                _ => break,
            }
        }
        Ok(e)
    }

    pub(super) fn is_parenthesised(&self, e: &Expr) -> bool {
        self.parens.contains_key(&(e.span.start, e.span.end))
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.tok().clone();
        let kind = match t.kind {
            TokenKind::Int(n) => ExprKind::Int(n),
            TokenKind::Decimal(n) => ExprKind::Decimal(n),
            TokenKind::Percent(n) => ExprKind::Percent(n),
            TokenKind::Date(year, month, day) => ExprKind::Date { year, month, day },
            TokenKind::Kw(Keyword::True) => ExprKind::Bool(true),
            TokenKind::Kw(Keyword::False) => ExprKind::Bool(false),
            TokenKind::Kw(Keyword::This) => ExprKind::This,
            TokenKind::Ident(text) => ExprKind::Path(vec![Ident { text, span: t.span }]),
            TokenKind::Str(segs) => {
                self.bump();
                let s = self.make_str(&segs, t.span);
                return Ok(Expr {
                    kind: ExprKind::Str(s),
                    span: t.span,
                });
            }
            TokenKind::Raw(_) => {
                let r = self.raw_block()?;
                return Ok(Expr {
                    span: r.span,
                    kind: ExprKind::Raw(r),
                });
            }
            TokenKind::LParen => {
                self.bump();
                let mut inner = self.in_parens(|p| {
                    let e = p.expr()?;
                    p.expect(TokenKind::RParen)?;
                    Ok(e)
                })?;
                let unwrapped = (inner.span.start, inner.span.end);
                inner.span = self.span_from(t.span.start);
                self.parens
                    .insert((inner.span.start, inner.span.end), unwrapped);
                return Ok(inner);
            }
            TokenKind::LBracket => {
                self.bump();
                let items = self.in_parens(|p| p.comma_list(TokenKind::RBracket, |p| p.expr()))?;
                return Ok(Expr {
                    kind: ExprKind::List(items),
                    span: self.span_from(t.span.start),
                });
            }
            _ => {
                self.expected("an expression");
                return Err(());
            }
        };
        self.bump();
        Ok(Expr { kind, span: t.span })
    }

    /// The current `paradox { … }` token as a [`RawBlock`].
    pub(super) fn raw_block(&mut self) -> PResult<RawBlock> {
        let t = self.bump();
        let TokenKind::Raw(r) = t.kind else {
            unreachable!("raw_block called on a non-raw token")
        };
        let mut interpolations = Vec::new();
        for (at, s, e) in r.interps {
            if let Some(expr) = self.sub_expr(s, e) {
                interpolations.push((at, expr));
            }
        }
        Ok(RawBlock {
            text: r.text,
            interpolations,
            span: t.span,
        })
    }

    /// Items separated by `,` (trailing comma allowed) up to and including `close`.
    pub(super) fn comma_list<T>(
        &mut self,
        close: TokenKind,
        mut one: impl FnMut(&mut Self) -> PResult<T>,
    ) -> PResult<Vec<T>> {
        let mut out = Vec::new();
        while !self.at(&close) {
            out.push(one(self)?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(close)?;
        Ok(out)
    }

    /// `( [arg {, arg}] )`, starting at `(`.
    pub(super) fn call_args(&mut self) -> PResult<Vec<Arg>> {
        self.expect(TokenKind::LParen)?;
        self.in_parens(|p| p.comma_list(TokenKind::RParen, |p| p.arg()))
    }

    fn arg(&mut self) -> PResult<Arg> {
        if matches!(self.peek(), TokenKind::Ident(_)) && self.nth(1).kind == TokenKind::Colon {
            let name = self.ident()?;
            self.bump();
            let value = self.expr()?;
            return Ok(Arg {
                name: Some(name),
                value,
            });
        }
        Ok(Arg {
            name: None,
            value: self.expr()?,
        })
    }

    /// `( expr )` as in `if (…)`.
    pub(super) fn paren_expr(&mut self) -> PResult<Expr> {
        self.expect(TokenKind::LParen)?;
        self.in_parens(|p| {
            let e = p.expr()?;
            p.expect(TokenKind::RParen)?;
            Ok(e)
        })
    }

    pub(super) fn path(&mut self) -> PResult<Vec<Ident>> {
        let mut p = vec![self.ident()?];
        while self.at(&TokenKind::Dot) && matches!(self.nth(1).kind, TokenKind::Ident(_)) {
            self.bump();
            p.push(self.ident()?);
        }
        Ok(p)
    }

    /// `Name(.Name)* [< type {, type} >]`.
    pub(super) fn type_expr(&mut self) -> PResult<TypeExpr> {
        let start = self.start();
        let name = self.path()?;
        let mut args = Vec::new();
        if self.at(&TokenKind::Lt) {
            self.bump();
            args = self.in_parens(|p| {
                let mut args = Vec::new();
                loop {
                    args.push(p.type_expr()?);
                    if !p.eat(&TokenKind::Comma) || p.at(&TokenKind::Gt) {
                        break;
                    }
                }
                // `List<Int>= x`: the lexer saw `>=`; split it into `>` `=`.
                if p.at(&TokenKind::Ge) {
                    let t = &mut p.toks[p.pos];
                    let gt_end = t.span.start + 1;
                    t.kind = TokenKind::Eq;
                    t.span.start = gt_end;
                    t.newline_before = false;
                    return Ok(args);
                }
                p.expect(TokenKind::Gt)?;
                Ok(args)
            })?;
        }
        Ok(TypeExpr {
            name,
            args,
            span: self.span_from(start),
        })
    }
}
