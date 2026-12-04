//! Items (contract 1 §3, §6, §8.4, §9).

use march_diagnostics::Diagnostic;

use super::{PResult, Parser};
use crate::ast::{
    BodyContext, ChildCount, ClassBase, ClassDecl, ClassEntry, ClauseSchemaKind, CondGroup,
    ConstDecl, ConstructDecl, ConstructFor, Context, DocComment, ExtendDecl, ExtendEntry,
    ExternDecl, FnKind, FunctionDecl, Import, Item, ItemKind, LowerWith, Param, SchemaEntry,
    SchemaEntryKind, SchemaName, StaticAssert, TypeExpr,
};
use crate::lexer::{Keyword, TokenKind};

impl Parser<'_> {
    /// Items up to `}` (or end of file when `top`). Doc comments between
    /// items become [`ItemKind::DocComment`] items.
    pub(super) fn item_list(&mut self, top: bool) -> Vec<Item> {
        let mut out = Vec::new();
        let mut last_end = if top { 0 } else { self.prev_end() };
        loop {
            while self.eat(&TokenKind::Semi) {}
            self.take_docs(&mut out, last_end);
            match self.peek() {
                TokenKind::Eof => break,
                TokenKind::RBrace if !top => break,
                TokenKind::RBrace => {
                    self.error_here("unexpected `}`");
                    self.bump();
                    continue;
                }
                _ => {}
            }
            let before = self.pos;
            match self.item() {
                Ok(it) => {
                    out.push(it);
                    self.end_of_stmt();
                }
                Err(()) => self.recover(before),
            }
            last_end = self.prev_end();
        }
        out
    }

    fn take_docs(&mut self, out: &mut Vec<Item>, last_end: u32) {
        let next = self.start();
        while let Some((span, text)) = self.docs.get(self.doc_idx).cloned() {
            if span.start >= next {
                break;
            }
            self.doc_idx += 1;
            if span.start >= last_end {
                out.push(Item {
                    attrs: Vec::new(),
                    public: false,
                    kind: ItemKind::DocComment(DocComment { text, span }),
                    span,
                });
            }
        }
    }

    fn item(&mut self) -> PResult<Item> {
        self.nested(|p| p.item_inner())
    }

    fn item_inner(&mut self) -> PResult<Item> {
        let start = self.start();
        let (attrs, group) = self.attributes()?;
        if let Some((cond, gstart)) = group {
            self.expect(TokenKind::LBrace)?;
            let saved = self.nl_ignore;
            self.nl_ignore = 0;
            let contents = self.item_list(false);
            self.nl_ignore = saved;
            self.close_brace()?;
            return Ok(Item {
                attrs,
                public: false,
                kind: ItemKind::CondGroup(CondGroup {
                    cond,
                    contents,
                    span: self.span_from(gstart),
                }),
                span: self.span_from(start),
            });
        }
        let public = self.eat(&TokenKind::Kw(Keyword::Pub));
        let kind = match self.peek() {
            TokenKind::Kw(Keyword::Import) => ItemKind::Import(self.import()?),
            TokenKind::Kw(Keyword::Const) => ItemKind::Const(self.const_decl()?),
            TokenKind::Kw(Keyword::Effect | Keyword::Trigger) => {
                ItemKind::Function(self.function()?)
            }
            TokenKind::Kw(Keyword::Comptime) => {
                if self.nth(1).kind == TokenKind::Kw(Keyword::Fn) {
                    ItemKind::Function(self.function()?)
                } else {
                    self.bump();
                    ItemKind::Comptime(self.block()?)
                }
            }
            TokenKind::Kw(Keyword::Class) => ItemKind::Class(self.class()?),
            // `extend Type {` extends a type; `extend keyword <object> …`
            // changes a game object through a construct (contract 1 §9.2).
            TokenKind::Kw(Keyword::Extend) if self.at_extend_construct() => {
                self.bump();
                let mut g = self.generic_decl()?;
                g.extend = true;
                ItemKind::Declaration(g)
            }
            TokenKind::Kw(Keyword::Extend) => ItemKind::Extend(self.extend()?),
            TokenKind::Kw(Keyword::Construct) => ItemKind::Construct(self.construct()?),
            TokenKind::Kw(Keyword::Extern) => ItemKind::Extern(self.extern_decl()?),
            TokenKind::Kw(Keyword::Static) => {
                self.bump();
                self.expect(TokenKind::Kw(Keyword::Assert))?;
                self.expect(TokenKind::LParen)?;
                let (cond, message) = self.in_parens(|p| {
                    let cond = p.expr()?;
                    let message = if p.eat(&TokenKind::Comma) && !p.at(&TokenKind::RParen) {
                        Some(p.str_lit()?)
                    } else {
                        None
                    };
                    p.eat(&TokenKind::Comma);
                    p.expect(TokenKind::RParen)?;
                    Ok((cond, message))
                })?;
                ItemKind::StaticAssert(StaticAssert { cond, message })
            }
            TokenKind::Raw(_) => {
                let r = self.raw_block()?;
                if !attrs.iter().any(|a| a.name.text == "file") {
                    self.diags.push(
                        Diagnostic::error(
                            "E0107",
                            "a top-level `paradox { … }` block needs `@file(\"path\")`",
                            r.span,
                        )
                        .with_help("add `@file(\"common/…/file.txt\")` on the line before"),
                    );
                }
                ItemKind::Raw(r)
            }
            TokenKind::Ident(_) => ItemKind::Declaration(self.generic_decl()?),
            _ => {
                self.expected("an item");
                return Err(());
            }
        };
        Ok(Item {
            attrs,
            public,
            kind,
            span: self.span_from(start),
        })
    }

    fn import(&mut self) -> PResult<Import> {
        self.bump();
        let mut path = vec![self.ident()?];
        let mut names = None;
        while self.eat(&TokenKind::Dot) {
            if self.eat(&TokenKind::LBrace) {
                names = Some(self.in_parens(|p| p.comma_list(TokenKind::RBrace, |p| p.ident()))?);
                break;
            }
            path.push(self.ident()?);
        }
        Ok(Import { path, names })
    }

    fn const_decl(&mut self) -> PResult<ConstDecl> {
        self.expect(TokenKind::Kw(Keyword::Const))?;
        let name = self.ident()?;
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.type_expr()?)
        } else {
            None
        };
        self.expect(TokenKind::Eq)?;
        let value = self.expr()?;
        Ok(ConstDecl { name, ty, value })
    }

    fn function(&mut self) -> PResult<FunctionDecl> {
        let kind = match self.bump().kind {
            TokenKind::Kw(Keyword::Effect) => FnKind::Effect,
            TokenKind::Kw(Keyword::Trigger) => FnKind::Trigger,
            _ => {
                self.expect(TokenKind::Kw(Keyword::Fn))?;
                FnKind::Comptime
            }
        };
        let name = self.ident()?;
        let params = self.params()?;
        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.type_expr()?)
        } else {
            None
        };
        let body = self.block()?;
        Ok(FunctionDecl {
            kind,
            name,
            params,
            ret,
            body,
        })
    }

    fn params(&mut self) -> PResult<Vec<Param>> {
        self.expect(TokenKind::LParen)?;
        self.in_parens(|p| {
            p.comma_list(TokenKind::RParen, |p| {
                let name = p.ident()?;
                p.expect(TokenKind::Colon)?;
                let ty = p.type_expr()?;
                let default = if p.eat(&TokenKind::Eq) {
                    Some(p.expr()?)
                } else {
                    None
                };
                Ok(Param { name, ty, default })
            })
        })
    }

    fn at_function(&self) -> bool {
        match self.peek() {
            TokenKind::Kw(Keyword::Effect | Keyword::Trigger) => true,
            TokenKind::Kw(Keyword::Comptime) => self.nth(1).kind == TokenKind::Kw(Keyword::Fn),
            _ => false,
        }
    }

    fn class(&mut self) -> PResult<ClassDecl> {
        self.bump();
        let name = self.ident()?;
        let params = self.params()?;
        let base = if self.eat(&TokenKind::Colon) {
            let start = self.start();
            let name = self.ident()?;
            let args = self.call_args()?;
            Some(ClassBase {
                name,
                args,
                span: self.span_from(start),
            })
        } else {
            None
        };
        let (entries, _) = self.braced(|p| p.class_entry())?;
        Ok(ClassDecl {
            name,
            params,
            base,
            entries,
        })
    }

    fn class_entry(&mut self) -> PResult<ClassEntry> {
        let start = self.start();
        let (attrs, group) = self.attributes()?;
        if let Some((cond, gstart)) = group {
            let (contents, _) = self.braced(|p| p.body_entry())?;
            return Ok(ClassEntry::Body(crate::ast::BodyEntry {
                attrs,
                kind: crate::ast::BodyEntryKind::CondGroup(CondGroup {
                    cond,
                    contents,
                    span: self.span_from(gstart),
                }),
                span: self.span_from(start),
            }));
        }
        if self.at_function() {
            let decl = self.function()?;
            return Ok(ClassEntry::Function {
                attrs,
                decl,
                span: self.span_from(start),
            });
        }
        if self.at(&TokenKind::Kw(Keyword::Const)) {
            let decl = self.const_decl()?;
            return Ok(ClassEntry::Const {
                attrs,
                decl,
                span: self.span_from(start),
            });
        }
        Ok(ClassEntry::Body(self.body_entry_rest(start, attrs)?))
    }

    /// At `extend ident x` where `x` is not `{` (nor the `<` / `.` of a
    /// type): the construct form of `extend`.
    fn at_extend_construct(&self) -> bool {
        matches!(self.nth(1).kind, TokenKind::Ident(_))
            && !matches!(
                self.nth(2).kind,
                TokenKind::LBrace | TokenKind::Lt | TokenKind::Dot
            )
    }

    fn extend(&mut self) -> PResult<ExtendDecl> {
        self.bump();
        let ty = self.type_expr()?;
        let (entries, _) = self.braced(|p| {
            let start = p.start();
            let (attrs, group) = p.attributes()?;
            if group.is_some() {
                p.diags.push(Diagnostic::error(
                    "E0102",
                    "`@if { }` groups are not allowed inside `extend`",
                    p.span_from(start),
                ));
                return Err(());
            }
            let public = p.eat(&TokenKind::Kw(Keyword::Pub));
            if p.eat(&TokenKind::Kw(Keyword::Var)) {
                let name = p.ident()?;
                p.expect(TokenKind::Colon)?;
                let ty = p.type_expr()?;
                let default = if p.eat(&TokenKind::Eq) {
                    Some(p.expr()?)
                } else {
                    None
                };
                return Ok(ExtendEntry::Var {
                    attrs,
                    public,
                    name,
                    ty,
                    default,
                    span: p.span_from(start),
                });
            }
            if p.at_function() {
                let decl = p.function()?;
                return Ok(ExtendEntry::Function {
                    attrs,
                    public,
                    decl,
                    span: p.span_from(start),
                });
            }
            p.expected("`var` or a function");
            Err(())
        })?;
        Ok(ExtendDecl { ty, entries })
    }

    fn extern_decl(&mut self) -> PResult<ExternDecl> {
        self.bump();
        let kind = self.word()?;
        let name = self.ident()?;
        let game_name = if self.eat(&TokenKind::Eq) {
            Some(self.str_lit()?)
        } else {
            None
        };
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.type_expr()?)
        } else {
            None
        };
        Ok(ExternDecl {
            kind,
            name,
            game_name,
            ty,
        })
    }

    fn construct(&mut self) -> PResult<ConstructDecl> {
        self.bump();
        let keyword = self.ident()?;
        let for_kind = if self.eat(&TokenKind::Kw(Keyword::For)) {
            if self.is_word("scope") {
                self.bump();
                Some(ConstructFor::AnyScope)
            } else {
                Some(ConstructFor::Type(self.type_expr()?))
            }
        } else {
            None
        };
        let (entries, _) = self.braced(|p| {
            let start = p.start();
            let kind = p.schema_entry()?;
            Ok(SchemaEntry {
                kind,
                span: p.span_from(start),
            })
        })?;
        Ok(ConstructDecl {
            keyword,
            for_kind,
            entries,
        })
    }

    fn schema_entry(&mut self) -> PResult<SchemaEntryKind> {
        let TokenKind::Ident(w) = self.peek().clone() else {
            self.expected("a schema entry");
            return Err(());
        };
        let kind = match w.as_str() {
            "name" => {
                self.bump();
                let kind = if self.is_word("id") {
                    self.bump();
                    if self.is_word("numeric") {
                        SchemaName::IdNumeric
                    } else if self.is_word("prefixed") {
                        SchemaName::IdPrefixed
                    } else {
                        self.expected("`numeric` or `prefixed`");
                        return Err(());
                    }
                } else if self.is_word("text") {
                    self.bump();
                    if self.is_word("optional") && !self.nl_before() {
                        self.bump();
                        return Ok(SchemaEntryKind::Name(SchemaName::TextOptional));
                    }
                    return Ok(SchemaEntryKind::Name(SchemaName::Text));
                } else if self.is_word("none") {
                    SchemaName::None
                } else if self.is_word("ident") {
                    SchemaName::Ident
                } else if self.is_word("object") {
                    self.bump();
                    return Ok(SchemaEntryKind::Name(SchemaName::Object(self.ident()?)));
                } else {
                    self.expected("`id`, `ident`, `text`, `none` or `object`");
                    return Err(());
                };
                self.bump();
                SchemaEntryKind::Name(kind)
            }
            "defines" => {
                self.bump();
                SchemaEntryKind::Defines(self.ident()?)
            }
            "field" => {
                self.bump();
                let name = self.ident()?;
                self.expect(TokenKind::Colon)?;
                let ty = self.type_expr()?;
                let default = if self.eat(&TokenKind::Eq) {
                    Some(self.expr()?)
                } else {
                    None
                };
                SchemaEntryKind::Field { name, ty, default }
            }
            "clause" => {
                self.bump();
                let name = self.ident()?;
                self.expect(TokenKind::Colon)?;
                let mut scope = None;
                let kind = if self.eat(&TokenKind::Kw(Keyword::Trigger)) {
                    if self.eat(&TokenKind::Kw(Keyword::In)) {
                        scope = Some(self.type_expr()?);
                    }
                    ClauseSchemaKind::Trigger
                } else {
                    self.expect_word("refs")?;
                    // `refs any Focus`: alternatives only (`||`).
                    if self.is_word("any") && matches!(self.nth(1).kind, TokenKind::Ident(_)) {
                        self.bump();
                        ClauseSchemaKind::RefsAny(self.type_expr()?)
                    } else {
                        ClauseSchemaKind::Refs(self.type_expr()?)
                    }
                };
                SchemaEntryKind::Clause { name, kind, scope }
            }
            "block" => {
                self.bump();
                let name = self.ident()?;
                self.expect(TokenKind::Colon)?;
                let ctx = self.context()?;
                let scope = if self.eat(&TokenKind::Kw(Keyword::In)) {
                    Some(self.type_expr()?)
                } else {
                    None
                };
                SchemaEntryKind::Block { name, ctx, scope }
            }
            "body" => {
                self.bump();
                self.expect(TokenKind::Colon)?;
                let ctx = match self.peek() {
                    TokenKind::Kw(Keyword::Effect) => BodyContext::Effect,
                    TokenKind::Kw(Keyword::Trigger) => BodyContext::Trigger,
                    TokenKind::Ident(s) if s == "decls" => BodyContext::Decls,
                    TokenKind::Ident(s) if s == "none" => BodyContext::None,
                    TokenKind::Ident(s) if s == "patch" => BodyContext::Patch,
                    TokenKind::Ident(s) if s == "map" => {
                        self.bump();
                        let (k, v) = self.map_types()?;
                        return Ok(SchemaEntryKind::Body(BodyContext::Map(k, v)));
                    }
                    _ => {
                        self.expected("`effect`, `trigger`, `decls`, `none`, `patch` or `map`");
                        return Err(());
                    }
                };
                self.bump();
                SchemaEntryKind::Body(ctx)
            }
            "child" => {
                self.bump();
                let keyword = self.ident()?;
                let count = if self.same_line(0) && self.is_word("many") {
                    self.bump();
                    Some(ChildCount::Many)
                } else if self.same_line(0) && self.is_word("one") {
                    self.bump();
                    Some(ChildCount::One)
                } else {
                    None
                };
                SchemaEntryKind::Child { keyword, count }
            }
            "section" => {
                self.bump();
                let keyword = self.ident()?;
                self.expect(TokenKind::Colon)?;
                let ty = self.type_expr()?;
                SchemaEntryKind::Section { keyword, ty }
            }
            "layout" => {
                self.bump();
                SchemaEntryKind::Layout
            }
            "from" => {
                self.bump();
                SchemaEntryKind::From(self.ident()?)
            }
            "form" => {
                self.bump();
                self.expect(TokenKind::Kw(Keyword::Extend))?;
                SchemaEntryKind::FormExtend
            }
            "adds" => {
                self.bump();
                self.expect_word("object")?;
                let kind = self.ident()?;
                let numbered = self.same_line(0) && self.is_word("numbered");
                if numbered {
                    self.bump();
                }
                SchemaEntryKind::AddsObject { kind, numbered }
            }
            "scopes" => {
                self.bump();
                self.expect_word("by")?;
                self.expect_word("object")?;
                SchemaEntryKind::ScopesByObject
            }
            "lower" => {
                self.bump();
                self.expect_word("with")?;
                if self.eat(&TokenKind::Kw(Keyword::Comptime)) {
                    self.expect(TokenKind::Kw(Keyword::Fn))?;
                    SchemaEntryKind::Lower(LowerWith::Comptime(self.path()?))
                } else {
                    self.expect_word("hook")?;
                    SchemaEntryKind::Lower(LowerWith::Hook(self.str_lit()?))
                }
            }
            _ => {
                self.expected("a schema entry (`name`, `form`, `defines`, `field`, `clause`, `block`, `body`, `child`, `section`, `layout`, `from`, `scopes by object` or `lower`)");
                return Err(());
            }
        };
        Ok(kind)
    }

    fn context(&mut self) -> PResult<Context> {
        if self.eat(&TokenKind::Kw(Keyword::Effect)) {
            Ok(Context::Effect)
        } else if self.eat(&TokenKind::Kw(Keyword::Trigger)) {
            Ok(Context::Trigger)
        } else if self.is_word("modifier") {
            self.bump();
            Ok(Context::Modifier)
        } else if self.is_word("map") {
            self.bump();
            let (k, v) = self.map_types()?;
            Ok(Context::Map(k, v))
        } else {
            self.expected("`effect`, `trigger`, `modifier` or `map`");
            Err(())
        }
    }

    /// `K -> V` after `map`.
    fn map_types(&mut self) -> PResult<(TypeExpr, TypeExpr)> {
        let key = self.type_expr()?;
        self.expect(TokenKind::Arrow)?;
        let value = self.type_expr()?;
        Ok((key, value))
    }
}
