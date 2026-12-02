//! Generic declarations and their bodies (contract 1 §8.1–§8.3).

use super::{PResult, Parser};
use crate::ast::{
    AssignOp, Attribute, BodyEntry, BodyEntryKind, Clause, CondGroup, DeclName, Expr, ExprKind,
    ForClause, GenericDecl, Stmt, StmtKind,
};
use crate::lexer::{Keyword, TokenKind};

impl Parser<'_> {
    /// `keyword [name] [for …] clause* [{ body }]`
    pub(super) fn generic_decl(&mut self) -> PResult<GenericDecl> {
        let start = self.start();
        let keyword = self.ident()?;
        let mut name = None;
        if self.same_line(0) {
            match self.peek() {
                TokenKind::Ident(_)
                    if !(self.nth(1).kind == TokenKind::LParen && self.same_line(1)) =>
                {
                    name = Some(DeclName::Ident(self.ident()?));
                }
                // `setup State(6)`: a PascalCase name directly followed by
                // `(` names a game object (a lowercase one is a clause:
                // `focus requires (X)`).
                TokenKind::Ident(w) if w.starts_with(|c: char| c.is_ascii_uppercase()) => {
                    let path = vec![self.ident()?];
                    name = Some(DeclName::Object(self.call_target(path)?));
                }
                TokenKind::Str(_) => name = Some(DeclName::Str(self.str_lit()?)),
                TokenKind::Date(year, month, day) => {
                    let (year, month, day) = (*year, *month, *day);
                    let span = self.bump().span;
                    name = Some(DeclName::Object(Expr {
                        kind: ExprKind::Date { year, month, day },
                        span,
                    }));
                }
                _ => {}
            }
        }
        let for_clause = if self.at(&TokenKind::Kw(Keyword::For)) && self.same_line(0) {
            Some(self.for_clause()?)
        } else {
            None
        };
        let mut clauses = Vec::new();
        while matches!(self.peek(), TokenKind::Ident(_))
            && self.same_line(0)
            && self.nth(1).kind == TokenKind::LParen
            && self.same_line(1)
        {
            let cstart = self.start();
            let cname = self.ident()?;
            let value = self.paren_expr()?;
            clauses.push(Clause {
                name: cname,
                value,
                span: self.span_from(cstart),
            });
        }
        let body = if self.at(&TokenKind::LBrace) {
            Some(self.braced(|p| p.body_entry())?.0)
        } else {
            None
        };
        Ok(GenericDecl {
            public: false,
            extend: false,
            keyword,
            name,
            for_clause,
            clauses,
            body,
            span: self.span_from(start),
        })
    }

    /// `for path [target]` (§8.2).
    fn for_clause(&mut self) -> PResult<ForClause> {
        let start = self.bump().span.start;
        let first = self.path()?;
        let at_call = |p: &Self| p.at(&TokenKind::LParen) && p.same_line(0);
        if at_call(self) {
            // `for State(6)`: the call is the target.
            let target = self.call_target(first)?;
            return Ok(ForClause {
                path: Vec::new(),
                target: Some(target),
                span: self.span_from(start),
            });
        }
        let mut target = None;
        if let TokenKind::Ident(w) = self.peek()
            && self.same_line(0)
        {
            let is_call = self.nth(1).kind == TokenKind::LParen && self.same_line(1);
            let type_like = w.starts_with(|c: char| c.is_ascii_uppercase());
            if !is_call {
                let p = self.path()?;
                let span = p[0].span.join(p[p.len() - 1].span);
                target = Some(Expr {
                    kind: ExprKind::Path(p),
                    span,
                });
            } else if type_like {
                let p = self.path()?;
                target = Some(self.call_target(p)?);
            }
            // else: `ident (` is a header clause.
        }
        Ok(ForClause {
            path: first,
            target,
            span: self.span_from(start),
        })
    }

    fn call_target(&mut self, path: Vec<crate::ast::Ident>) -> PResult<Expr> {
        let span = path[0].span.join(path[path.len() - 1].span);
        let callee = Expr {
            kind: ExprKind::Path(path),
            span,
        };
        let args = self.call_args()?;
        Ok(Expr {
            span: self.span_from(span.start),
            kind: ExprKind::Call {
                callee: Box::new(callee),
                args,
            },
        })
    }

    pub(super) fn body_entry(&mut self) -> PResult<BodyEntry> {
        self.nested(|p| p.body_entry_inner())
    }

    fn body_entry_inner(&mut self) -> PResult<BodyEntry> {
        let start = self.start();
        let (attrs, group) = self.attributes()?;
        if let Some((cond, gstart)) = group {
            let (contents, _) = self.braced(|p| p.body_entry())?;
            return Ok(BodyEntry {
                attrs,
                kind: BodyEntryKind::CondGroup(CondGroup {
                    cond,
                    contents,
                    span: self.span_from(gstart),
                }),
                span: self.span_from(start),
            });
        }
        self.body_entry_rest(start, attrs)
    }

    /// A body entry after its attributes (§8.2a).
    pub(super) fn body_entry_rest(
        &mut self,
        start: u32,
        attrs: Vec<Attribute>,
    ) -> PResult<BodyEntry> {
        let kind = match self.peek() {
            TokenKind::Kw(Keyword::Comptime) if self.nth(1).kind == TokenKind::LBrace => {
                self.bump();
                BodyEntryKind::Comptime(self.block()?)
            }
            TokenKind::Ident(_) if self.nth(1).kind == TokenKind::LBrace && self.same_line(1) => {
                let name = self.ident()?;
                let block = self.block()?;
                BodyEntryKind::Block {
                    name,
                    stmts: block.stmts,
                }
            }
            _ if self.at_decl_start() => BodyEntryKind::Nested(self.generic_decl()?),
            TokenKind::Kw(Keyword::Pub) => BodyEntryKind::Nested(self.pub_decl()?),
            _ => {
                let sstart = self.start();
                let kind = self.stmt_body()?;
                self.classify_entry(kind, sstart)
            }
        };
        Ok(BodyEntry {
            attrs,
            kind,
            span: self.span_from(start),
        })
    }

    /// `ident = e` → Field, `ident(args)` → ClauseOrCall, else Stmt.
    fn classify_entry(&mut self, kind: StmtKind, start: u32) -> BodyEntryKind {
        match kind {
            StmtKind::Assign {
                target,
                op: AssignOp::Assign,
                value,
            } if self.single_ident(&target) => {
                let ExprKind::Path(mut p) = target.kind else {
                    unreachable!()
                };
                BodyEntryKind::Field {
                    key: p.remove(0),
                    value,
                }
            }
            StmtKind::Expr(Expr {
                kind: ExprKind::Call { callee, args },
                span,
            }) if self.single_ident(&callee)
                && !self.parens.contains_key(&(span.start, span.end)) =>
            {
                let ExprKind::Path(mut p) = callee.kind else {
                    unreachable!()
                };
                BodyEntryKind::ClauseOrCall {
                    name: p.remove(0),
                    args,
                }
            }
            kind => BodyEntryKind::Stmt(Stmt {
                attrs: Vec::new(),
                kind,
                span: self.span_from(start),
            }),
        }
    }

    fn single_ident(&self, e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Path(p) if p.len() == 1) && !self.is_parenthesised(e)
    }
}
