//! GPU map scene for MARCH Studio (part 2, track M1): renders `march-map`
//! data with a custom wgpu pipeline inside egui. Plan:
//! docs/superpowers/plans/2026-12-01-studio-m1-map-renderer.md.

pub mod camera;
pub mod labels;
pub mod modes;
pub mod pick;
pub mod scene;

pub use camera::MapCamera;
pub use modes::{Legend, MapMode};
pub use scene::{MapSelection, Scene, Tables};

use march_studio_ui::StudioCtx;

/// The map scene tab.
#[derive(Default)]
pub struct MapView;

impl MapView {
    pub fn new() -> Self {
        MapView
    }

    pub fn ui(&mut self, _ui: &mut egui::Ui, _cx: &mut StudioCtx) {}
}
