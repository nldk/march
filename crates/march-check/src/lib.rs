//! Checks beyond type checking (spec §9, track G): lints over the checked
//! program, the mod conflict checker, the `error.log` translator and
//! save-compatibility warnings. Game-agnostic: game knowledge comes from
//! [`CheckRules`](march_gamepack::checks::CheckRules) (`GamePack::check_rules`)
//! and the pack's [`PackData`](march_gamepack::data::PackData).
//!
//! | Entry point | Codes |
//! |---|---|
//! | [`lint`] over a [`Program`] | W1101–W1106 |
//! | [`check_conflicts`] | W1110–W1114 |
//! | [`translate_log`] | W1120 |
//! | [`save_compat`], [`stale_ids`] | W1130, W0702 |
//! | [`test_runner`], [`parse_test_log`], [`TestReport`] (`march test`) | — |
//!
//! Diagnostics that have no source location (a removed ID, another mod's
//! file) use [`UNLOCATED`]; renderers show their message and help only.

pub mod codes;
mod conflicts;
mod fs;
mod lints;
mod log;
mod program;
mod saves;
mod sprites;
mod testrun;

pub use conflicts::{
    ConflictInput, Descriptor, OtherMod, check_conflicts, installed_mods, read_descriptor,
    read_mod_files,
};
pub use lints::{LintContext, lint};
pub use log::{LogEntry, LogTarget, lookup, parse_log_line, translate_log};
pub use program::{Allow, Program};
pub use saves::{
    SavedIds, build_ids_file_name, ids_file_name, installed_ids_file_name, save_compat, stale_ids,
};
pub use sprites::{scan_sprites, sprites_in_files, sprites_in_gfx};
pub use testrun::{
    Outcome, SourcePos, SourceText, TEST_MARKER, TestEntry, TestIndex, TestOutcome, TestReport,
    TestRun, parse_test_log, test_runner, tests_file_name,
};

use march_diagnostics::{FileId, Span};

/// Span for diagnostics without a place in the project's sources: a file id
/// no source database has.
pub const UNLOCATED: Span = Span {
    file: FileId(u32::MAX),
    start: 0,
    end: 0,
};
