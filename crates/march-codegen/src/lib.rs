//! Code generation: typed IR → Paradox script, localisation and source maps.

mod functions;
mod lower;

pub use functions::{Emission, EmitHint, FnBody, FnDef, FnPlan, INLINE_MAX_SIZE, ir_size};
pub use lower::{LowerCtx, lower_arg, lower_effects, lower_trigger, negate_arg, scope_keys};
