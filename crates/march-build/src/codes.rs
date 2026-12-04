//! Diagnostic codes of the build tool (contract 4 §4, range 09).

/// `mod.toml`, `march.lock`, `march.ids.toml` or a library manifest is invalid.
pub const INVALID_PROJECT_FILE: &str = "E0901";
/// `mod.game` names a game pack this `march` does not have.
pub const UNKNOWN_GAME: &str = "E0902";
/// `--variant` is not in `[variants]`, or `--with` is not a `[mods]` key.
pub const UNKNOWN_VARIANT: &str = "E0903";
/// A library could not be fetched or found, or has no matching version.
pub const LIBRARY_UNRESOLVED: &str = "E0904";
/// Requirements on one library cannot be unified.
pub const LIBRARY_CONFLICT: &str = "E0905";
/// The compile stage is not available in this build of `march`.
pub const COMPILER_UNAVAILABLE: &str = "E0906";
/// A locked library's files no longer match the checksum in `march.lock`.
pub const CHECKSUM_MISMATCH: &str = "E0907";
/// A generated output path is absolute, leaves the mod folder or is duplicated.
pub const INVALID_OUTPUT_PATH: &str = "E0908";
/// A change on top of a game file (a `setup`) without a game install to
/// read the file from.
pub const SETUP_WITHOUT_INSTALL: &str = "E0909";
/// The game file a `setup` changes does not exist (in the game or the
/// variant's mods).
pub const SETUP_TARGET_MISSING: &str = "E0910";
/// A `setup` removes something (`-=`) the game file does not have.
pub const SETUP_REMOVES_NOTHING: &str = "W0904";
/// A state setup gives the state to a country without a core on it while
/// it was a core of the previous owner.
pub const SETUP_OWNER_WITHOUT_CORE: &str = "W0905";
/// A `[mods]` dependency is not installed.
pub const MOD_NOT_INSTALLED: &str = "W0901";
/// The installed game's version is not covered by `mod.game_version`.
pub const GAME_VERSION_MISMATCH: &str = "W0902";
/// A numbered mod object (a new state) in a build that writes output,
/// without game data to number it after the game's own (contract 2 §5).
pub const NUMBERED_WITHOUT_GAME: &str = "E0705";
/// A numbered mod object got another number than in the last build: saves
/// made before do not match (contract 3 §4).
pub const NUMBER_CHANGED: &str = "W0705";
