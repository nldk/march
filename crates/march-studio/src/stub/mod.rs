//! Local stand-ins for Studio crates still being built, used while those
//! land (cargo feature `stub-inspector`; see `crate::seams`). Each has the
//! pinned signature of the crate it stands in for.

#[cfg(feature = "stub-inspector")]
pub mod inspector;
