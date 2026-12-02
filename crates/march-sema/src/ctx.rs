//! The evaluation context: locals, mode, current scope and class instances.

use crate::items::{FnId, ModId};
use crate::value::TExpr;
use march_ir::ir::{IrEffect, IrTrigger};
use std::collections::HashMap;

/// What statements and calls mean right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Effect context: statements become effects.
    Effect,
    /// Trigger context: expressions become triggers.
    Trigger,
    /// Compile time: everything is evaluated.
    Comptime,
}

#[derive(Debug, Clone)]
pub(crate) struct Local {
    pub value: TExpr,
    pub mutable: bool,
    /// Name span of its definition, when known (for tools).
    pub def: Option<march_diagnostics::Span>,
}

#[derive(Debug)]
pub(crate) struct Ctx {
    /// Module whose names are visible.
    pub module: ModId,
    /// Module whose name prefix/ID key is used for generated declarations
    /// (the instantiation site inside class bodies).
    pub id_module: ModId,
    pub frames: Vec<HashMap<String, Local>>,
    pub mode: Mode,
    /// Evaluating a condition (calls resolve to triggers).
    pub cond: bool,
    /// Scope type per scope depth; empty = no scope (`this` invalid).
    pub scopes: Vec<Option<String>>,
    /// Scope type of `root`.
    pub root_ty: Option<String>,
    /// Scope type of `from` (a schema's `from` field: a targeted
    /// decision's target); kept across the blocks of a declaration.
    pub from_ty: Option<String>,
    /// Checking a function body without knowing its arguments.
    pub generic: bool,
    /// The function whose body this is.
    pub func: Option<FnId>,
    /// Generated-ID parts of enclosing class instances.
    pub instance: Vec<String>,
    /// Effects that must run before the current statement (runtime temps,
    /// calls inside expressions).
    pub pre: Vec<IrEffect>,
    /// Triggers that must come before the condition being built (trigger
    /// temporaries for runtime arithmetic, `crate::gamevalue`).
    pub pre_t: Vec<IrTrigger>,
}

/// What [`Ctx::enter_scope`] replaced.
pub(crate) struct SavedScope {
    scopes: Vec<Option<String>>,
    root_ty: Option<String>,
    mode: Mode,
    cond: bool,
}

impl Ctx {
    pub fn new(module: ModId, mode: Mode) -> Ctx {
        Ctx {
            module,
            id_module: module,
            frames: vec![HashMap::new()],
            mode,
            cond: false,
            scopes: Vec::new(),
            root_ty: None,
            from_ty: None,
            generic: false,
            func: None,
            instance: Vec::new(),
            pre: Vec::new(),
            pre_t: Vec::new(),
        }
    }

    /// Current scope depth (0 = the block's own scope, −1 = no scope).
    pub fn depth(&self) -> i32 {
        self.scopes.len() as i32 - 1
    }

    pub fn has_scope(&self) -> bool {
        !self.scopes.is_empty()
    }

    /// Type of `this`.
    pub fn scope_ty(&self) -> Option<String> {
        self.scopes.last().cloned().flatten()
    }

    pub fn push_frame(&mut self) {
        self.frames.push(HashMap::new());
    }

    pub fn pop_frame(&mut self) {
        self.frames.pop();
        if self.frames.is_empty() {
            self.frames.push(HashMap::new());
        }
    }

    pub fn bind(&mut self, name: &str, value: TExpr, mutable: bool) {
        self.frames.last_mut().expect("a frame").insert(
            name.to_owned(),
            Local {
                value,
                mutable,
                def: None,
            },
        );
    }

    /// [`Ctx::bind`] with the span of the name's definition.
    pub fn bind_at(
        &mut self,
        name: &str,
        def: march_diagnostics::Span,
        value: TExpr,
        mutable: bool,
    ) {
        self.frames.last_mut().expect("a frame").insert(
            name.to_owned(),
            Local {
                value,
                mutable,
                def: Some(def),
            },
        );
    }

    pub fn lookup(&self, name: &str) -> Option<&Local> {
        self.frames.iter().rev().find_map(|f| f.get(name))
    }

    pub fn lookup_mut(&mut self, name: &str) -> Option<&mut Local> {
        self.frames.iter_mut().rev().find_map(|f| f.get_mut(name))
    }

    /// Starts a block whose `this` has type `scope` (depth 0).
    pub fn enter_scope(
        &mut self,
        scope: Option<String>,
        root: Option<String>,
        mode: Mode,
    ) -> SavedScope {
        SavedScope {
            scopes: std::mem::replace(&mut self.scopes, vec![scope]),
            root_ty: std::mem::replace(&mut self.root_ty, root),
            mode: std::mem::replace(&mut self.mode, mode),
            cond: std::mem::replace(&mut self.cond, false),
        }
    }

    /// Switches the mode only (scope unchanged).
    pub fn enter_mode(&mut self, mode: Mode) -> SavedScope {
        SavedScope {
            scopes: self.scopes.clone(),
            root_ty: self.root_ty.clone(),
            mode: std::mem::replace(&mut self.mode, mode),
            cond: std::mem::replace(&mut self.cond, false),
        }
    }

    pub fn leave(&mut self, saved: SavedScope) {
        self.scopes = saved.scopes;
        self.root_ty = saved.root_ty;
        self.mode = saved.mode;
        self.cond = saved.cond;
    }
}
