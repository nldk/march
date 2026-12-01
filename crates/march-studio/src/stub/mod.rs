//! Local stand-ins for the crates of Studio tracks 2 and 4–6, used while
//! those land (cargo features `stub-ui`, `stub-views`; see
//! `crate::seams`). Each implements exactly what the shell calls, with the
//! pinned signatures.

#[cfg(feature = "stub-ui")]
pub mod ui;
#[cfg(feature = "stub-views")]
pub mod views;
