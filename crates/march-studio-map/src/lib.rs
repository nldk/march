//! GPU map scene for MARCH Studio (part 2, track M1): renders `march-map`
//! data with a custom wgpu pipeline inside egui. Plan:
//! docs/superpowers/plans/2026-12-01-studio-m1-map-renderer.md.

pub mod camera;
pub mod card;
pub mod flags;
pub mod gpu;
pub mod labels;
pub mod load;
pub mod look;
pub mod modes;
pub mod pick;
pub mod picker;
pub mod province_tool;
pub mod scene;
pub mod smooth;
pub mod state_tool;
pub mod style;
mod view;

pub use camera::MapCamera;
pub use flags::FlagSource;
pub use gpu::{init, init_with, is_initialised, renderer_ready};
pub use load::{Loaded, MapSpec, Unavailable};
pub use modes::{Legend, MapMode};
pub use picker::{MapPicker, PickOutcome, PickerHost, PickerMap};
pub use province_tool::{ProvinceEvent, ProvinceTool, ProvinceToolState, SharedProvinceTool};
pub use scene::{MapSelection, Scene, Tables};
pub use state_tool::{SharedTool, StateTool, ToolEvent, ToolState};
pub use view::{MapLayer, MapOverlay, MapView};
