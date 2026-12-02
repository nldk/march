//! Hook "setup": a country's starting position or a state's setup
//! (packs/hoi4/lib/setup.march) as changes on top of the game's own
//! history file ([`march_ir::ir::FilePatch`]); the build applies them to
//! the file as it stands in the install (and the variant's mods).

use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::{LoweringInput, LoweringOutput};

pub(crate) struct SetupHook;

impl LoweringHook for SetupHook {
    /// The setup writes its own localisation keys (a faction's name).
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, _input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        Ok(LoweringOutput::default())
    }
}
