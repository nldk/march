//! Statements (contract 1 §7).

use super::{PResult, Parser};
use crate::ast::{AssignOp, Block, CondGroup, GenericDecl, Stmt, StmtKind};
use crate::lexer::{Keyword, TokenKind};

fn assign_op(k: &TokenKind) -> Option<AssignOp> {
    Some(match k {
        TokenKind::Eq => AssignOp::Assign,
        TokenKind::PlusEq => AssignOp::AddAssign,
        TokenKind::MinusEq => AssignOp::SubAssign,
        TokenKind::StarEq => AssignOp::MulAssign,
        TokenKind::SlashEq => AssignOp::DivAssign,
        _ => return None,
    })
}

impl Parser<'_> {
    /// `{ stmt* }`
    pub(super) fn block(&mut self) -> PResult<Block> {
        let (stmts, span) = self.braced(|p| p.stmt())?;
        Ok(Block { stmts, span })
    }

    pub(super) fn stmt(&mut self) -> PResult<Stmt> {
        self.nested(|p| p.stmt_inner())
    }

    fn stmt_inner(&mut self) -> PResult<Stmt> {
        let start = self.start();
        let (attrs, group) = self.attributes()?;
        let kind = match group {
            Some((cond, gstart)) => {
                let (contents, _) = self.braced(|p| p.stmt())?;
                StmtKind::CondGroup(CondGroup {
                    cond,
                    contents,
                    span: self.span_from(gstart),
                })
            }
            None => self.stmt_body()?,
        };
        Ok(Stmt {
            attrs,
            kind,
            span: self.span_from(start),
        })
    }

    /// The current token can start a generic declaration in statement
    /// context: `ident ident|"str"|for|{` on one line.
    pub(super) fn at_decl_start(&self) -> bool {
        matches!(self.peek(), TokenKind::Ident(_))
            && self.same_line(1)
            && matches!(
                self.nth(1).kind,
                TokenKind::Ident(_)
                    | TokenKind::Str(_)
                    | TokenKind::Date(..)
                    | TokenKind::Kw(Keyword::For)
                    | TokenKind::LBrace
            )
    }

    /// `pub keyword …`: a nested declaration marked public.
    pub(super) fn pub_decl(&mut self) -> PResult<GenericDecl> {
        self.bump();
        if !self.at_decl_start() {
            self.expected("a declaration after `pub` (`pub focus Name { … }`)");
            return Err(());
        }
        let mut g = self.generic_decl()?;
        g.public = true;
        Ok(g)
    }

    fn at_stmt_end(&self) -> bool {
        matches!(
            self.peek(),
            TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
        ) || self.nl_before()
    }

    /// A statement without attributes.
    pub(super) fn stmt_body(&mut self) -> PResult<StmtKind> {
        match self.peek() {
            TokenKind::Kw(Keyword::Let) | TokenKind::Kw(Keyword::Var) => {
                let is_let = self.bump().kind == TokenKind::Kw(Keyword::Let);
                let name = self.ident()?;
                let ty = if self.eat(&TokenKind::Colon) {
                    Some(self.type_expr()?)
                } else {
                    None
                };
                self.expect(TokenKind::Eq)?;
                let value = self.expr()?;
                Ok(if is_let {
                    StmtKind::Let { name, ty, value }
                } else {
                    StmtKind::Var { name, ty, value }
                })
            }
            TokenKind::Kw(Keyword::If) => self.if_stmt(),
            TokenKind::Kw(Keyword::For) => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let (var, iter, filter) = self.in_parens(|p| {
                    let var = p.ident()?;
                    p.expect(TokenKind::Kw(Keyword::In))?;
                    let iter = p.expr()?;
                    let filter = if p.eat(&TokenKind::Kw(Keyword::Where)) {
                        Some(p.paren_expr()?)
                    } else {
                        None
                    };
                    p.expect(TokenKind::RParen)?;
                    Ok((var, iter, filter))
                })?;
                let body = self.block()?;
                Ok(StmtKind::For {
                    var,
                    iter,
                    filter,
                    body,
                })
            }
            TokenKind::Kw(Keyword::While) => {
                self.bump();
                let cond = self.paren_expr()?;
                let body = self.block()?;
                Ok(StmtKind::While { cond, body })
            }
            TokenKind::Kw(Keyword::Return) => {
                self.bump();
                if self.at_stmt_end() {
                    Ok(StmtKind::Return(None))
                } else {
                    Ok(StmtKind::Return(Some(self.expr()?)))
                }
            }
            TokenKind::Kw(Keyword::Comptime) if self.nth(1).kind == TokenKind::LBrace => {
                self.bump();
                Ok(StmtKind::Comptime(self.block()?))
            }
            _ if self.at_decl_start() => Ok(StmtKind::Decl(self.generic_decl()?)),
            TokenKind::Kw(Keyword::Pub) => Ok(StmtKind::Decl(self.pub_decl()?)),
            _ => {
                let e = self.expr()?;
                if let Some(op) = assign_op(self.peek()) {
                    self.bump();
                    let value = self.expr()?;
                    return Ok(StmtKind::Assign {
                        target: e,
                        op,
                        value,
                    });
                }
                if let crate::ast::ExprKind::Raw(_) = &e.kind
                    && !self.is_parenthesised(&e)
                {
                    let crate::ast::ExprKind::Raw(r) = e.kind else {
                        unreachable!()
                    };
                    return Ok(StmtKind::Raw(r));
                }
                Ok(StmtKind::Expr(e))
            }
        }
    }

    fn if_stmt(&mut self) -> PResult<StmtKind> {
        self.bump();
        let mut branches = vec![(self.paren_expr()?, self.block()?)];
        let mut els = None;
        while self.eat(&TokenKind::Kw(Keyword::Else)) {
            if self.eat(&TokenKind::Kw(Keyword::If)) {
                branches.push((self.paren_expr()?, self.block()?));
            } else {
                els = Some(self.block()?);
                break;
            }
        }
        Ok(StmtKind::If { branches, els })
    }
}
