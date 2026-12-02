//! Schema entry `scopes by object` (contract 1 §8.3): a `name object T`
//! declaration's body is typed with the scopes the game pack's data gives
//! the object naming it (`[[object]]`, contract 2 §4.10) — `this`, `root`,
//! `from`, and aliases bound as names in the body (`defender` → `FROM`,
//! `state` → `FROM.FROM`).

use crate::checker::Checker;
use crate::ctx::Ctx;
use crate::expr::scope_texpr;
use crate::schema::SchemaInfo;
use crate::value::{ScopeBase, ScopeVal};
use march_gamepack::data::ObjectScopes;
use march_syntax::ast::GenericDecl;

impl<'a> Checker<'a> {
    /// The scopes of the object naming a `scopes by object` declaration
    /// (its generated ID is the object's game name). Types the pack has no
    /// scope type for are left out (untyped).
    pub(crate) fn object_scopes(&self, info: &SchemaInfo<'a>, id: &str) -> Option<ObjectScopes> {
        if !info.scopes_by_object {
            return None;
        }
        let mut os = self.data.object_scopes(info.schema.name_object()?, id)?;
        let known = |t: &mut Option<String>| {
            if t.as_deref().is_some_and(|t| !self.is_scope_type(t)) {
                *t = None;
            }
        };
        let this_given = os.this.is_some();
        known(&mut os.this);
        known(&mut os.root);
        known(&mut os.from);
        known(&mut os.from_from);
        // An unknown `this` type is untyped, not "no scope".
        if this_given && os.this.is_none() {
            os.this = Some(String::new());
        }
        Some(os)
    }

    /// Called after the declaration's scope is entered: no scope when the
    /// object has no `this`, and its aliases bound in the current frame.
    pub(crate) fn enter_object_scopes(&self, cx: &mut Ctx, os: &ObjectScopes, g: &GenericDecl) {
        let ty = |t: &Option<String>| t.clone().filter(|t| !t.is_empty());
        if os.this.is_none() {
            cx.scopes.clear();
        }
        let span = g.name.as_ref().map_or(g.keyword.span, |n| n.span());
        for (alias, target) in &os.aliases {
            let (base, t) = match target.as_str() {
                // `ROOT` when it is the same scope: valid at any depth,
                // where `this` of the body would become `PREV` chains.
                "this" if os.this.is_some() && os.root.is_none() => (ScopeBase::Root, ty(&os.this)),
                "this" if os.this.is_some() => (ScopeBase::Current(0), ty(&os.this)),
                "root" => (ScopeBase::Root, cx.root_ty.clone()),
                "from" => (ScopeBase::From, ty(&os.from)),
                "from.from" => (ScopeBase::FromFrom, ty(&os.from_from)),
                _ => continue,
            };
            let sv = ScopeVal {
                base,
                links: Vec::new(),
                ty: t,
            };
            cx.bind_at(alias, span, scope_texpr(sv, span), false);
        }
    }
}
