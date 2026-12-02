//! Diagnostic codes used by the checker (registry: contract 4 §4).

pub const UNKNOWN_NAME: &str = "E0201";
pub const SHADOWED_LIBRARY: &str = "W0201";
pub const UNUSED_IMPORT: &str = "W0202";
pub const SHADOWED_IMPORT: &str = "W0203";
pub const PRIVATE_ITEM: &str = "E0202";
pub const DUPLICATE: &str = "E0203";

pub const WRONG_SCOPE: &str = "E0301";
pub const TYPE_MISMATCH: &str = "E0302";
pub const UNIT_MISMATCH: &str = "E0303";
pub const NO_COMPARE_TRIGGER: &str = "E0305";
pub const ADD_ONLY: &str = "E0306";
pub const BAD_ARGS: &str = "E0307";
pub const BAD_ASSIGN: &str = "E0308";
pub const RUNTIME_MATH: &str = "E0309";
pub const WRONG_CONTEXT: &str = "E0310";
pub const VAR_DEFAULT: &str = "E0311";
pub const UNCHECKED_OBJECT: &str = "W0301";

pub const NOT_CONST: &str = "E0401";
pub const ASSERT_FAILED: &str = "E0402";
pub const COMPTIME_ONLY: &str = "E0403";
pub const EVAL: &str = "E0404";
pub const CONST_CYCLE: &str = "E0405";
pub const EFFECT_AT_COMPTIME: &str = "E0406";
pub const UNKNOWN_MOD: &str = "E0407";

pub const RECURSION: &str = "E0501";
pub const EFFECT_RETURNS: &str = "E0502";
pub const TRIGGER_STMT: &str = "E0503";
pub const COMPTIME_DEPTH: &str = "E0504";
pub const CLASS_CYCLE: &str = "E0506";
pub const MISSING_RETURN: &str = "E0505";
pub const DEPRECATED: &str = "W0501";

pub const UNKNOWN_CONSTRUCT: &str = "E0601";
pub const CONSTRUCT_OUTSIDE_PACK: &str = "E0602";
pub const WRONG_FOR: &str = "E0603";
pub const UNKNOWN_CLAUSE: &str = "E0604";
pub const MISSING_FIELD: &str = "E0605";
pub const NOT_ALLOWED: &str = "E0606";
pub const CONSTRUCT_PLACEMENT: &str = "E0607";
pub const BAD_LAYOUT: &str = "E0608";
pub const ATTR_PLACEMENT: &str = "E0609";
pub const OTHER_PARENT: &str = "E0610";
pub const UNKNOWN_MODIFIER: &str = "E0611";
/// A second `body: patch` declaration (a `setup`) for the same game object.
pub const DUPLICATE_PATCH: &str = "E0612";
/// A date literal that is no date (`1936.13.1`).
pub const BAD_DATE: &str = "E0613";
/// `extend keyword …` where the keyword has no `form extend` schema.
pub const NOT_EXTENDABLE: &str = "E0614";
/// A `form extend` schema without `name object T` or `body: patch`.
pub const BAD_FORM_EXTEND: &str = "E0615";

pub const BAD_ID_ATTR: &str = "E0704";

pub const PACK_LIB: &str = "E0802";
pub const LOWERING: &str = "E0803";

/// `@allow(name)` with a name that is not a lint name or lint code.
pub const UNKNOWN_LINT: &str = "W1107";
