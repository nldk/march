//! Hook "setup": a country's starting position or a state's setup
//! (packs/hoi4/lib/setup.march) as changes on top of the game's own
//! history file ([`march_ir::ir::FilePatch`]); the build applies them to
//! the file as it stands in the install (and the variant's mods).

use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::{FilePatch, PatchTarget};
use march_ir::{LoweringInput, LoweringOutput};

pub(crate) struct SetupHook;

/// The country of a country setup (`setup BEL`); `None` for a state's.
fn country(input: &LoweringInput) -> Option<&str> {
    let id = input.decl.generated_id.as_str();
    (!id.is_empty() && !id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

impl LoweringHook for SetupHook {
    /// The setup writes its own localisation keys (a faction's name).
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let mut out = LoweringOutput::default();
        // The starting army (track C, crates/march-hoi4/src/army/setup.rs).
        if let Some(tag) = country(input) {
            let armies = crate::army::setup_armies(input, tag)?;
            out.files.extend(armies.files);
            if !armies.steps.is_empty() {
                out.patches.push(FilePatch {
                    target: PatchTarget::Country(tag.to_string()),
                    steps: armies.steps,
                    span: input.decl.span,
                });
            }
        }
        Ok(out)
    }

    fn lint(&self, input: &LoweringInput) -> Vec<Diagnostic> {
        country(input)
            .and_then(|tag| crate::army::setup_armies(input, tag).ok())
            .map(|a| a.warnings)
            .unwrap_or_default()
    }
}
