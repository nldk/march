//! Code generation: typed IR → Paradox script, localisation and source maps.

mod lower;

pub use lower::{LowerCtx, lower_arg, lower_effects, lower_trigger, negate_arg, scope_keys};
