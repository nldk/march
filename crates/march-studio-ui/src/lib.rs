//! Theme, fonts, icons, widgets and the shared studio context for MARCH Studio.
//! Interfaces pinned by docs/superpowers/plans/2026-12-01-march-studio-part1.md (Task 0).

use std::path::PathBuf;

pub mod fonts;
#[doc(hidden)]
pub mod gallery;
pub mod highlight;
pub mod sprites;
mod theme;
mod toasts;
pub mod widgets;

/// Phosphor icons (regular weight), e.g. `icons::FLOPPY_DISK`.
pub use egui_phosphor::regular as icons;
pub use fonts::install_fonts;
pub use sprites::SpriteCache;
pub use theme::{Metrics, Palette, Theme, ThemeKind, contrast, luminance};
pub use toasts::{ToastKind, Toasts};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Selection {
    #[default]
    None,
    Decl(march_edit::DeclPath),
    File(PathBuf),
}

pub struct StudioCtx<'a> {
    pub ws: &'a mut march_edit::Workspace,
    pub selection: &'a mut Selection,
    pub theme: &'a Theme,
    pub sprites: &'a mut SpriteCache,
    pub toasts: &'a mut Toasts,
}
