//! The Hearts of Iron IV game pack. The only crate allowed to name HOI4.
//!
//! Contract 2 (`docs/contracts/02-game-pack.md`) describes what a game pack
//! provides; this crate is the Rust part of the HOI4 pack whose data and
//! MARCH code live in `packs/hoi4/`.

pub mod army;
mod army_catalog;
mod assets;
mod bonus;
mod character;
mod decision;
mod descriptor;
mod docs;
mod event;
mod focus;
mod game;
mod game_enums;
mod ideology;
mod install;
pub mod layout;
mod manifest;
mod map;
mod map_files;
mod on_action;
mod opinion;
pub mod preview;
mod setup;
mod spirit;
pub mod start;
pub mod states;
pub mod states_layout;
mod states_lower;
mod tech_data;
mod technology;
pub mod templates;
mod testing;
mod traits;
mod util;
mod visuals;

pub use docs::{
    default_cache_dir, modifier_good_when, parse_docs, parse_modifiers, parse_values, scope_name,
    sync_generated,
};
pub use ideology::IDEOLOGY_KEYS;
pub use install::library_paths;
pub use manifest::{ModDirs, PackManifest, StartupFile};

use march_diagnostics::Diagnostic;
use march_gamepack::checks::CheckRules;
use march_gamepack::data::{PackData, PackError};
use march_gamepack::{
    GameData, GamePack, GeneratedLayer, LoweringHook, Os, OutputKind, StartupEffects,
    VariableSyntax,
};
use march_ir::ir::{IrDecl, IrLoc};
use march_pdx::PdxOp;
use march_preview::TreePreview;
use march_project::Manifest;
use std::path::{Path, PathBuf};

pub struct Hoi4Pack {
    root: PathBuf,
    lib_dir: PathBuf,
    manifest: PackManifest,
    data: PackData,
    /// `checks.toml`: rules for `march check`.
    checks: CheckRules,
    /// Hook "ideology": `[ideologies] own_file` and the rule names of the
    /// pack's data.
    ideology: ideology::IdeologyHook,
}

impl Hoi4Pack {
    /// Loads the pack from a folder laid out like `packs/hoi4/`, overlay data
    /// only (degraded mode: no generated layer).
    pub fn from_dir(root: &Path) -> Result<Hoi4Pack, PackError> {
        Self::load(root, None)
    }

    /// Loads the pack; `generated` is a `generated.toml` written by
    /// `sync_generated`, merged under the overlay (contract 2 §3).
    pub fn load(root: &Path, generated: Option<&Path>) -> Result<Hoi4Pack, PackError> {
        let manifest = PackManifest::load(&root.join("pack.toml"))?;
        let overlay = PackData::load_dir(&root.join("data/overlay"))?;
        let data = match generated {
            Some(path) => {
                let text = std::fs::read_to_string(path).map_err(|source| PackError::Io {
                    path: path.to_owned(),
                    source,
                })?;
                PackData::from_toml(&text)
                    .map_err(|source| PackError::Toml {
                        path: path.to_owned(),
                        source,
                    })?
                    .overlay(overlay)
            }
            None => overlay,
        };
        let checks_path = root.join("checks.toml");
        let checks_text =
            std::fs::read_to_string(&checks_path).map_err(|source| PackError::Io {
                path: checks_path.clone(),
                source,
            })?;
        let checks = CheckRules::from_toml(&checks_text).map_err(|source| PackError::Toml {
            path: checks_path,
            source,
        })?;
        let ideology = ideology::IdeologyHook {
            own_file: manifest.ideologies.own_file,
            rules: data
                .enums
                .iter()
                .find(|e| e.name == "IdeologyRule")
                .map(|e| e.values.clone())
                .unwrap_or_default(),
        };
        Ok(Hoi4Pack {
            root: root.to_owned(),
            lib_dir: root.join("lib"),
            manifest,
            data,
            checks,
            ideology,
        })
    }

    /// The pack folder of this source tree (tests, development builds). The
    /// `march` binary finds installed or embedded packs itself
    /// (`march-cli/src/packs.rs`).
    pub fn bundled() -> Result<Hoi4Pack, PackError> {
        Self::from_dir(&Self::bundled_root())
    }

    pub fn bundled_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/hoi4")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &PackManifest {
        &self.manifest
    }

    /// [`sync_generated`] with this pack's documentation paths.
    pub fn sync_generated(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError> {
        docs::sync_with(install, cache, &self.manifest)
    }
}

pub(crate) const VARIABLES: VariableSyntax = VariableSyntax {
    set: "set_variable",
    add: "add_to_variable",
    sub: "subtract_from_variable",
    mul: "multiply_variable",
    div: "divide_variable",
    check: "check_variable",
    reference_prefix: "var:",
    // Trigger forms (triggers_documentation.md): always true.
    temp_set: "set_temp_variable",
    temp_add: "add_to_temp_variable",
    temp_sub: "subtract_from_temp_variable",
    temp_mul: "multiply_temp_variable",
    temp_div: "divide_temp_variable",
};

/// HOI4 script only uses `<`, `>` and `=` (checked against the 1.20 game files).
pub(crate) const COMPARE_OPS: [PdxOp; 3] = [PdxOp::Lt, PdxOp::Gt, PdxOp::Eq];

/// The game objects the hooks read (`GamePack::hook_objects`): the
/// ideology hook's (`PartyIdeology`, `SubIdeology`) and the technology
/// hook's (technologies, their folders and the shown ones, the units
/// `stats for` names).
const HOOK_OBJECTS: &[&str] = &[
    "PartyIdeology",
    "SubIdeology",
    "Technology",
    "TechFolder",
    "VisibleTechnology",
    "SubUnit",
    "UnitCategory",
    // A new state's MARCH name (its file name).
    "State",
];

impl GamePack for Hoi4Pack {
    fn id(&self) -> &str {
        &self.manifest.id
    }

    fn data(&self) -> &PackData {
        &self.data
    }

    fn lib_dir(&self) -> &Path {
        &self.lib_dir
    }

    fn hook(&self, name: &str) -> Option<&dyn LoweringHook> {
        match name {
            "event" => Some(&event::EventHook),
            "focusTree" => Some(&focus::FocusTreeHook),
            "testRunner" => Some(&testing::TestRunnerHook),
            "spirit" => Some(&spirit::SpiritHook),
            "decisionCategory" => Some(&decision::DecisionCategoryHook),
            "extendCategory" => Some(&decision::ExtendCategoryHook),
            "character" => Some(&character::CharacterHook),
            "trait" => Some(&traits::TraitHook),
            "opinionModifier" => Some(&opinion::OpinionModifierHook),
            // Setups, new states and province changes: one hook, as the
            // state layout is decided for all of them at once.
            "setup" => Some(&states::StatesHook),
            "onAction" => Some(&on_action::OnActionHook),
            "ideology" => Some(&self.ideology),
            "technology" => Some(&technology::TechnologyHook),
            "option" | "focus" | "test" | "expect" | "decision" | "characterRole" | "flag"
            | "bonus" | "armyPart" | "setupPart" | "ideologyPart" => Some(&event::ChildHook),
            _ => None,
        }
    }

    fn descriptor(&self, manifest: &Manifest, mod_dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        descriptor::files(manifest, mod_dir)
    }

    fn default_mod_dir(&self, os: Os) -> Option<PathBuf> {
        let dirs = &self.manifest.mod_dir;
        let rel = match os {
            Os::Linux => &dirs.linux,
            Os::Windows => &dirs.windows,
            Os::MacOs => &dirs.macos,
        };
        // On Windows `Documents/…` follows the Documents known folder (it
        // may be redirected, e.g. into OneDrive), as the game does.
        let user = march_gamepack::platform::UserDirs::current();
        march_gamepack::platform::resolve_user_path(rel, &user)
    }

    fn detect_install(&self) -> Option<PathBuf> {
        install::find_game(&self.manifest.steam_folder)
    }

    fn load_game(&self, install: Option<&Path>) -> Result<GameData, PackError> {
        let Some(dir) = install else {
            return Ok(GameData::default());
        };
        game::load(dir)
    }

    /// States the variant's mods add (`history/states` after the mods).
    fn add_mod_objects(&self, game: &mut GameData, files: &march_ir::GameFiles) {
        if files.mods.is_empty() {
            return;
        }
        let states = game.objects.entry("State".into()).or_default();
        let known: std::collections::HashSet<String> =
            states.iter().map(|s| s.id.clone()).collect();
        let mut added: Vec<u32> = states_layout::state_ids(files)
            .into_iter()
            .filter(|id| !known.contains(&id.to_string()))
            .collect();
        added.sort_unstable();
        added.dedup();
        for id in added {
            states.push(march_gamepack::GameObject {
                id: id.to_string(),
                name: format!("STATE_{id}"),
                props: [("coastal".to_string(), "no".to_string())].into(),
            });
        }
    }

    /// The mod's state layout: provinces' `state`, states' `coastal`.
    fn game_after_declarations(&self, game: &GameData, decls: &[&IrDecl]) -> Option<GameData> {
        states::game_after(game, decls)
    }

    fn output_path(&self, kind: &OutputKind, mod_id: &str) -> String {
        match kind {
            OutputKind::ScriptedEffects => format!("common/scripted_effects/{mod_id}_effects.txt"),
            OutputKind::ScriptedTriggers => {
                format!("common/scripted_triggers/{mod_id}_triggers.txt")
            }
            OutputKind::Localisation { language } => {
                format!("localisation/{language}/{mod_id}_l_{language}.yml")
            }
        }
    }

    fn variables(&self) -> &VariableSyntax {
        &VARIABLES
    }

    fn compare_ops(&self) -> &[PdxOp] {
        &COMPARE_OPS
    }

    fn comptime_lists(&self) -> Vec<(String, String)> {
        self.manifest
            .comptime_lists
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    fn check_rules(&self) -> Option<&CheckRules> {
        Some(&self.checks)
    }

    /// Database files wrap their entries, once per file (vanilla never
    /// repeats the wrapper): `ideas = { country = { … } }`, `characters =
    /// { … }`, `leader_traits = { … }`, `opinion_modifiers = { … }`,
    /// `ideologies = { … }`, `on_actions = { on_startup = { effect = { … }
    /// } }` and the decisions file's `<category> = { … }`.
    fn merge_depth(&self, path: &str) -> usize {
        if path.starts_with("common/ideas/") {
            2
        } else if path.starts_with("common/characters/")
            || path.starts_with("common/country_leader/")
            || path.starts_with("common/unit_leader/")
            || path.starts_with("common/opinion_modifiers/")
            || path.starts_with("common/ideologies/")
        {
            1
        } else if path.starts_with("common/technologies/") {
            // `technologies = { <tech> = { … } }`: a new technology's
            // `path` to the one after it merges into its block.
            2
        } else if path.starts_with("common/on_actions/") {
            3
        } else if path.starts_with("common/decisions/") && !path.contains("/categories/") {
            1
        } else {
            0
        }
    }

    fn preview(
        &self,
        decl: &IrDecl,
        loc: &[IrLoc],
    ) -> Option<Result<TreePreview, Vec<Diagnostic>>> {
        (decl.construct == "focusTree").then(|| preview::focus_tree_preview(decl, loc))
    }

    fn generated_layer(&self) -> Option<&dyn GeneratedLayer> {
        Some(self)
    }

    fn installed_version(&self, install: &Path) -> Option<String> {
        docs::game_version(install).ok().flatten()
    }

    fn start_data(&self, install: &Path) -> Option<Box<dyn march_gamepack::start::StartData>> {
        Some(Box::new(start::Hoi4Start::new(install)))
    }

    /// `1.20.0.0` → `1.20.*`; no install → `default_game_version`.
    fn new_game_version(&self, installed: Option<&str>) -> Option<String> {
        match installed {
            Some(version) => {
                let version = version.trim().trim_start_matches('v');
                let parts: Vec<&str> = version.split('.').take(2).collect();
                Some(format!("{}.*", parts.join(".")))
            }
            None => self.manifest.default_game_version.clone(),
        }
    }

    fn steam_app_id(&self) -> Option<u64> {
        self.manifest.steam_app_id
    }

    /// The launcher writes the workshop item ID into both descriptors when
    /// the mod is uploaded.
    fn descriptor_preserved_keys(&self) -> &[&str] {
        &["remote_file_id"]
    }

    /// 1.20 documents `set_temp_variable`, `add_to_temp_variable`, … as
    /// effects too (effects_documentation.md, "Supported Scopes: any"), and
    /// vanilla reads a temporary set in a country inside
    /// `every_controlled_state` (common/scripted_effects/
    /// ROM_scripted_effects.txt, `unit_count_target`): temporaries live
    /// for the whole effect, across scopes, and are never saved.
    fn effect_temporaries(&self) -> bool {
        true
    }

    /// `set_variable = { global.x = 1 }`, read as `var:global.x` (used this
    /// way throughout the 1.20 game files).
    fn global_variable_prefix(&self) -> Option<&str> {
        Some("global.")
    }

    fn asset_spec(&self) -> Option<march_assets::AssetSpec> {
        Some(assets::spec())
    }

    /// The ideology hook checks new ideologies and sub-ideologies against
    /// the game's (E1361); the technology hook places new technologies and
    /// checks that the research screen shows them (`technology.rs`).
    fn hook_objects(&self) -> &[&str] {
        HOOK_OBJECTS
    }

    /// `pack.toml [startup]`: `on_actions = { on_startup = { effect = { … } } }`
    /// in `common/on_actions/<mod_id>_on_actions.txt`.
    fn startup_effects(&self, mod_id: &str) -> Option<StartupEffects> {
        let s = self.manifest.startup.as_ref()?;
        Some(StartupEffects {
            path: s.path.replace("{mod_id}", mod_id),
            blocks: s.blocks.clone(),
        })
    }

    fn army_start(
        &self,
        install: &Path,
        tag: &str,
        at: march_gamepack::start::Date,
    ) -> Option<march_gamepack::start::ArmyStart> {
        let path = army::read::country_file(install, tag)?;
        let text = game::read_text(&path)?;
        let nodes = march_pdx::reader::read_script(&text, march_diagnostics::FileId(0)).0;
        let all = march_gamepack::start::DlcSet::all(&army::read::known_dlcs(install));
        army::read::read_army_start(install, tag, &nodes, at, &all)
    }

    fn import_army(
        &self,
        install: &Path,
        tag: &str,
        at: march_gamepack::start::Date,
    ) -> Option<String> {
        army::import::import_army_from_install(install, tag, at)
    }

    fn army_start_for(
        &self,
        install: &Path,
        tag: &str,
        at: march_gamepack::start::Date,
        dlc: &march_gamepack::start::DlcSet,
    ) -> Option<march_gamepack::start::ArmyStart> {
        let path = army::read::country_file(install, tag)?;
        let text = game::read_text(&path)?;
        let nodes = march_pdx::reader::read_script(&text, march_diagnostics::FileId(0)).0;
        army::read::read_army_start(install, tag, &nodes, at, dlc)
    }

    fn import_army_for(
        &self,
        install: &Path,
        tag: &str,
        at: march_gamepack::start::Date,
        dlc: &march_gamepack::start::DlcSet,
    ) -> Option<String> {
        army::import::import_army_for(install, tag, at, dlc)
    }

    fn army_dlc(
        &self,
        game: &march_gamepack::GameData,
        army: &march_gamepack::start::ArmyStart,
    ) -> Vec<String> {
        army::data::army_dlc(game, army)
    }

    fn visuals(&self) -> Option<&dyn march_gamepack::visuals::Visuals> {
        Some(&visuals::Hoi4Visuals)
    }

    /// The 1936 map: `map/`, `history/states`, country tags and colours.
    fn map_source(&self) -> Option<&dyn march_map::MapSource> {
        Some(&map::Hoi4Map)
    }
}

impl GeneratedLayer for Hoi4Pack {
    fn cached_path(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError> {
        docs::cached_path(install, cache)
    }

    fn sync(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError> {
        self.sync_generated(install, cache)
    }

    fn load_with(&self, generated: &Path) -> Result<Box<dyn GamePack>, PackError> {
        Hoi4Pack::load(&self.root, Some(generated)).map(|p| Box::new(p) as Box<dyn GamePack>)
    }
}
