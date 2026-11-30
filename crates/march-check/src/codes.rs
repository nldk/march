//! Diagnostic codes of the checks (contract 4 §4, range 11) and the lint
//! names `@allow(...)` accepts.

/// An event (or other `unreferenced` construct) nothing fires. `neverFired`.
pub const NEVER_FIRED: &str = "W1101";
/// A focus (or other `prerequisites` construct) that can never become
/// available. `neverAvailable`.
pub const NEVER_AVAILABLE: &str = "W1102";
/// A flag or variable checked but never set. `neverSet`.
pub const NEVER_SET: &str = "W1103";
/// A flag or variable set but never checked. `neverChecked`.
pub const NEVER_CHECKED: &str = "W1104";
/// Player-visible text without localisation. `missingLoc`.
pub const MISSING_LOC: &str = "W1105";
/// A sprite reference no known sprite matches. `missingIcon`.
pub const MISSING_ICON: &str = "W1106";
/// Another mod writes the same file.
pub const SAME_FILE: &str = "W1110";
/// Another mod (or the base game) defines the same ID in another file.
pub const SAME_ID: &str = "W1111";
/// Another mod (or the base game) defines the same localisation key.
pub const SAME_LOC_KEY: &str = "W1112";
/// Another mod's `replace_path` covers a folder this mod writes to.
pub const REPLACED_FOLDER: &str = "W1113";
/// A file of another mod could not be read and was skipped.
pub const UNREADABLE_FILE: &str = "W1114";
/// An `error.log` entry about one of this mod's files.
pub const GAME_ERROR: &str = "W1120";
/// An ID existing saves may use is gone (removed or renamed).
pub const SAVE_INCOMPATIBLE: &str = "W1130";
/// A `march.ids.toml` entry no declaration uses any more (contract 3 §4).
pub const STALE_ID: &str = "W0702";

/// `(lint name, code)` pairs: the names `@allow(...)` accepts.
pub const LINT_NAMES: &[(&str, &str)] = &[
    ("neverFired", NEVER_FIRED),
    ("neverAvailable", NEVER_AVAILABLE),
    ("neverSet", NEVER_SET),
    ("neverChecked", NEVER_CHECKED),
    ("missingLoc", MISSING_LOC),
    ("missingIcon", MISSING_ICON),
];
