//! What the decision view needs from the Studio: everything the event
//! editor's host gives ([`EventHost`]: documents, check, edits, sprites,
//! the Inspector's condition/effect lists, the map picker) plus the modifier
//! list and the game data (names on place chips). The real [`StudioCtx`]
//! implements it; tests use fakes.

use march_edit::DeclPath;
use march_gamepack::GameData;
use march_studio_event::EventHost;
use march_studio_inspector::StudioEnv;
use march_studio_ui::StudioCtx;
use std::sync::Arc;

pub trait DecisionHost: EventHost {
    /// The visual list over a modifier block (`modifiers { … }`) of `decl`
    /// (`source`: its current entries). Default: the effect list.
    fn modifier_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, source: &str) {
        self.effect_list(ui, decl, block, source);
    }

    /// The Studio's selected declaration (the view follows it to a
    /// decision of its category). Default: none.
    fn selected(&self) -> Option<DeclPath> {
        None
    }

    /// The installed game's data of the latest check (names of states and
    /// countries on chips when the map is not loaded). Default: none.
    fn game_data(&self) -> Option<Arc<GameData>> {
        None
    }
}

impl DecisionHost for StudioCtx<'_> {
    fn selected(&self) -> Option<DeclPath> {
        match &*self.selection {
            march_studio_ui::Selection::Decl(d) => Some(d.clone()),
            _ => None,
        }
    }

    fn game_data(&self) -> Option<Arc<GameData>> {
        self.ws.latest_check().and_then(|c| c.game.clone())
    }

    fn modifier_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, _source: &str) {
        // `None`: the list takes its mode (modifier rows) from the schema.
        let mut env = StudioEnv::new(self);
        march_studio_inspector::ui::lists::block_list(ui, &mut env, decl, block, None);
    }
}
