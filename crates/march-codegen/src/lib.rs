//! Code generation (track C): typed IR → Paradox script files, localisation
//! files and a source map. Game-agnostic: everything game-specific comes from
//! the [`GamePack`](march_gamepack::GamePack).
//!
//! # Entry point
//!
//! ```ignore
//! let out: CodegenOutput = march_codegen::generate(&input, &registry, pack);
//! // out.files: Vec<GeneratedFile { path, bytes }>  (paths relative to the mod folder)
//! // out.source_map: march_project::paths::SourceMap
//! // out.functions: BTreeMap<name, Emission>        (inline / scripted / dropped)
//! // out.diagnostics: Vec<Diagnostic>               (E12xx + hook diagnostics)
//! ```
//!
//! What [`generate`] does, in order:
//!
//! 1. **Functions** ([`FnDef`]): decides per function whether it is inlined,
//!    emitted as one scripted effect/trigger, or dropped (spec §5.4, see
//!    [`FnPlan`]), then replaces `CallScripted` of inlined functions with their
//!    bodies *in the IR*, so lowering hooks only see calls to functions that
//!    really exist in the output.
//! 2. **Items** ([`Item`], source order): an [`Item::Decl`] is lowered by the
//!    game pack hook its construct schema names (`lower with hook "…"`); an
//!    [`Item::Lowered`] carries output already produced by a comptime-fn
//!    lowering (track B's evaluator); an [`Item::Raw`] is a top-level
//!    `@file("…") paradox { }` block. Only top-level declarations are lowered
//!    here: a hook is responsible for its declaration's `children`.
//! 3. **Assembly**: nodes for the same output path are concatenated in item
//!    order (a top-level `key = value` node a lowering repeats exactly — e.g.
//!    an event namespace before every event — is written only the first time);
//!    scripted effects/triggers are appended to
//!    `GamePack::output_path(ScriptedEffects/ScriptedTriggers)`; localisation is
//!    written per language to `GamePack::output_path(Localisation { .. })`.
//!    Files are returned sorted by path.
//!
//! # Lowering for hooks
//!
//! Game pack hooks receive IR blocks (`IrDecl::blocks`, `IrClause::Trigger`)
//! and should lower them with [`lower_effects`] / [`lower_trigger`] and a
//! [`LowerCtx`] built from their pack, so all output follows the same rules.
//!
//! # Source map
//!
//! Nodes lowered here map their first output line to the IR span they came
//! from (nested nodes too). Hook and comptime output is opaque: each of its
//! top-level nodes maps to the declaration's / item's span. A localisation
//! entry maps to its `IrLoc` span. To look up an arbitrary output line, take the
//! nearest entry at or before it. Spans whose file is not in
//! [`CodegenInput::files`] produce no entry.
//!
//! # Diagnostics
//!
//! E1201 recursion reached code generation, E1202 effect/trigger function used
//! in the wrong context, E1203 construct cannot be lowered (unknown, no hook,
//! or comptime lowering missing), E1204 invalid output path, E1205 one
//! localisation key with two texts. Hook diagnostics are passed through.
//! Files are still returned when there are errors (for the language server);
//! the build tool must not write them.

mod assemble;
mod functions;
mod lower;

pub use assemble::generate;
pub use functions::{Emission, EmitHint, FnBody, FnDef, FnPlan, INLINE_MAX_SIZE, ir_size};
pub use lower::{
    LowerCtx, key_text, lower_arg, lower_effects, lower_entries, lower_modifiers, lower_trigger,
    negate_arg, scope_keys,
};

use march_diagnostics::{Diagnostic, FileId, Span};
use march_ir::LoweringOutput;
use march_ir::ir::{IrDecl, IrLoc, IrVar};
use march_project::paths::SourceMap;
use std::collections::BTreeMap;

/// Everything code generation needs from earlier stages.
#[derive(Debug, Clone)]
pub struct CodegenInput {
    pub mod_id: String,
    /// Source file paths relative to the project root, forward slashes.
    pub files: BTreeMap<FileId, String>,
    /// Top-level items in source order.
    pub items: Vec<Item>,
    /// Generated `effect`/`trigger` functions (and `extend` methods).
    pub functions: Vec<FnDef>,
    /// Persistent `extend` variables; those with a non-zero default are
    /// set when a game starts (`GamePack::startup_effects`).
    pub vars: Vec<IrVar>,
    /// Localisation entries not tied to an item; written after the items' ones.
    pub loc: Vec<IrLoc>,
    /// Language of the source text. Default `english`.
    pub default_language: String,
    /// Other languages (track F's CSV import).
    pub translations: Vec<Translation>,
    /// Facts about the build passed on to lowering hooks
    /// (`LoweringInput::build`).
    pub build: march_ir::BuildContext,
}

impl Default for CodegenInput {
    fn default() -> Self {
        CodegenInput {
            mod_id: String::new(),
            files: BTreeMap::new(),
            items: Vec::new(),
            functions: Vec::new(),
            vars: Vec::new(),
            loc: Vec::new(),
            default_language: "english".into(),
            translations: Vec::new(),
            build: march_ir::BuildContext::default(),
        }
    }
}

/// One top-level item.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A construct instance lowered by the game pack hook its schema names.
    /// `loc` holds the keys the checker built for it and its children
    /// (`LoweringInput::loc`).
    Decl { decl: IrDecl, loc: Vec<IrLoc> },
    /// Output of a construct lowered by a comptime fn (track B's evaluator).
    /// `loc` is the checker's loc for the declaration; `output.loc` is extra.
    /// `span` is the declaration's span (for the source map).
    Lowered {
        output: LoweringOutput,
        loc: Vec<IrLoc>,
        span: Span,
    },
    /// A top-level `@file("path") paradox { … }` block; text is appended to
    /// `path` (relative to the mod folder).
    Raw {
        path: String,
        text: String,
        span: Span,
    },
}

/// Translated texts for one language, by localisation key. Keys missing here
/// fall back to the default-language text; keys unknown to the source are ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    pub language: String,
    pub entries: BTreeMap<String, String>,
}

/// One output file, relative to the mod folder (forward slashes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct CodegenOutput {
    /// Sorted by path.
    pub files: Vec<GeneratedFile>,
    pub source_map: SourceMap,
    /// What became of each function.
    pub functions: BTreeMap<String, Emission>,
    /// The default-language localisation as written to its file (`None`
    /// when there is no localisation). The build tool makes the other
    /// languages from it.
    pub loc: Option<march_pdx::LocFile>,
    /// Changes to the game's own files (`LoweringOutput::patches`, e.g. a
    /// starting-position setup), in declaration order. The build applies
    /// them to the game's files.
    pub patches: Vec<march_ir::ir::FilePatch>,
    pub diagnostics: Vec<Diagnostic>,
}
