//! MARCH Studio: a Unity-style visual editor for MARCH mods. This crate is
//! the application shell (Studio track 3): welcome screen, docked panels,
//! toolbar with ▶ Play, Hierarchy, Console, Project panel, Settings and the
//! saving flows. The Inspector and the scene editors come from their own
//! crates through `seams`.

pub mod actions;
pub mod app;
pub mod close;
pub mod conflict;
pub mod dialogs;
pub mod dock;
pub mod icons;
pub mod jobs;
pub mod kit;
pub mod layout;
pub mod packs;
pub mod panels;
pub mod seams;
pub mod settings;
pub mod stub;
pub mod testing;
pub mod toolbar;
pub mod welcome;

pub use app::{Screen, Studio};
