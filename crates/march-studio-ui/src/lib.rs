//! Theme, fonts, icons, widgets and the shared studio context for MARCH Studio.
//! Interfaces pinned by docs/superpowers/plans/2026-12-01-march-studio-part1.md (Task 0).

use std::path::PathBuf;

pub mod fonts;
#[doc(hidden)]
pub mod gallery;
pub mod highlight;
pub mod icons;
pub mod map_highlight;
pub mod maplit;
pub mod pick;
pub mod places;
pub mod shared;
pub mod sprites;
mod theme;
mod toasts;
pub mod widgets;

pub use fonts::install_fonts;
pub use map_highlight::{Highlight, MapHighlight};
pub use pick::{PickNames, PickedItem};
pub use sprites::SpriteCache;
pub use theme::{Metrics, Palette, Theme, ThemeKind, contrast, luminance};
pub use toasts::{ToastKind, Toasts};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Selection {
    #[default]
    None,
    Decl(march_edit::DeclPath),
    File(PathBuf),
    /// A state picked on the map (game id).
    State(u32),
    /// A province picked on the map (game id).
    Province(u32),
    /// A country picked on the map (tag).
    Country(String),
    /// Several states picked on the map (Studio part 4, the Map tab's
    /// Setup mode: Shift+click or a box), in the order picked.
    States(Vec<u32>),
}

/// What a field asks the map picker for (Studio part 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    State,
    Province,
    Country,
    States,
    Provinces,
    Countries,
}

/// What the map picker returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    State(u32),
    Province(u32),
    Country(String),
    States(Vec<u32>),
    Provinces(Vec<u32>),
    Countries(Vec<String>),
}

/// Turns the user's pick into the edits that write it into the source.
pub type OnPick = Box<dyn FnOnce(&Picked) -> Vec<march_edit::EditOp>>;

/// A request from a view to open the map picker. When the user chooses,
/// the shell calls `on_pick` and applies the returned edits.
pub struct PickRequest {
    pub kind: PickKind,
    /// Current value of the field, preselected in the picker.
    pub current: Option<Picked>,
    /// Optional restriction shown to the user and enforced by the picker,
    /// as a MARCH condition over the candidate (`owner == BEL`).
    pub constraint: Option<String>,
    pub on_pick: OnPick,
}

/// The pending picker request; the shell owns the open picker.
#[derive(Default)]
pub struct Picker {
    pending: Option<PickRequest>,
}

impl Picker {
    /// Asks the shell to open the picker (replaces an earlier pending request).
    pub fn request(&mut self, req: PickRequest) {
        self.pending = Some(req);
    }
    /// Takes the pending request (the shell calls this once per frame).
    pub fn take(&mut self) -> Option<PickRequest> {
        self.pending.take()
    }
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
}

pub struct StudioCtx<'a> {
    pub ws: &'a mut march_edit::Workspace,
    pub selection: &'a mut Selection,
    pub theme: &'a Theme,
    pub sprites: &'a mut SpriteCache,
    pub toasts: &'a mut Toasts,
    /// Opens the map picker for a field (Studio part 2).
    pub picker: &'a mut Picker,
    /// Objects to highlight on the Map tab, and "Show on map" (Studio
    /// part 2, filter preview; see [`map_highlight`]).
    pub highlight: &'a mut MapHighlight,
}
