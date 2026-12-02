//! Shared by the army tests: a small hand-written install shaped like the
//! 1.20 game's files, and compiling MARCH source with its game data and a
//! build context (`requires_dlc`).
#![allow(dead_code)]

use march_diagnostics::{FileId, Severity};
use march_gamepack::{GameData, GamePack};
use std::path::PathBuf;

#[path = "../common/mod.rs"]
pub mod common;

/// Country history (BEL-like: DLC chain of `set_oob`, BBA air if/else,
/// naval OOB, a 1939 bookmark re-setting the OOBs).
pub const BEL_HISTORY: &str = "capital = 6\n\
IF = {\n\tlimit = { has_dlc = \"Gotterdammerung\" has_dlc = \"La Resistance\" }\n\tset_oob = \"BEL_WW_1936_lar\"\n\
\tELSE_IF = {\n\t\tlimit = { has_dlc = \"Gotterdammerung\" NOT = { has_dlc = \"La Resistance\" } }\n\t\tset_oob = \"BEL_WW_1936\"\n\t}\n\
\tELSE_IF = {\n\t\tlimit = { NOT = { has_dlc = \"Gotterdammerung\" } }\n\t\tset_oob = \"BEL_1936\"\n\t}\n}\n\
if = {\n\tlimit = { has_dlc = \"By Blood Alone\" }\n\tset_air_oob = \"BEL_1936_air_bba\"\n\
\telse = {\n\t\tset_air_oob = \"BEL_1936_air_legacy\"\n\t}\n}\n\
if = {\n\tlimit = { has_dlc = \"Man the Guns\" }\n\tset_naval_oob = \"BEL_1936_naval_mtg\"\n\
\telse = {\n\t\tset_naval_oob = \"BEL_1936_naval_legacy\"\n\t}\n}\n\
set_research_slots = 3\n\
1939.1.1 = {\n\tset_politics = { ruling_party = democratic }\n\
\tIF = {\n\t\tlimit = { has_dlc = \"Gotterdammerung\" }\n\t\tset_oob = \"BEL_WW_1939\"\n\t}\n\
\tIF = {\n\t\tlimit = { NOT = { has_dlc = \"Gotterdammerung\" } }\n\t\tset_oob = \"BEL_1939\"\n\t}\n}\n";

pub const BEL_WW_1936_LAR: &str = "\u{feff}division_template = {\n\
\tname = \"Division d'Infanterie\"\n\tdivision_names_group = BEL_INF_01\n\
\tregiments = {\n\t\tinfantry = { x = 0 y = 0 }\n\t\tinfantry = { x = 0 y = 1 }\n\t\tinfantry = { x = 1 y = 0 }\n\
\t\tartillery_brigade = { x = 2 y = 0 }\n\t}\n\tsupport = {\n\t\trecon = { x = 0 y = 0 }\n\t}\n}\n\
division_template = {\n\tname = \"Cavalerie\"\n\tdivision_names_group = BEL_CAV_01\n\ttemplate_counter = 93\n\
\tregiments = {\n\t\tarmored_car = { x = 0 y = 0 }\n\t}\n\tpriority = 2\n}\n\
create_colonial_division_template = {\n\tsubject = COG\n\tdivision_template = {\n\t\tname = \"Force Publique\"\n\
\t\tregiments = { infantry = { x = 0 y = 0 } }\n\t}\n}\n\
units = {\n\tdivision = { # \"4e\"\n\t\tdivision_name = {\n\t\t\tis_name_ordered = yes\n\t\t\tname_order = 4\n\t\t}\n\
\t\tlocation = 6446\n\t\tdivision_template = \"Division d'Infanterie\"\n\t\tstart_experience_factor = 0.2\n\
\t\tstart_equipment_factor = 0.5\n\t}\n\
\tdivision = {\n\t\tname = \"1e Cavalerie\"\n\t\tlocation = 516\n\t\tdivision_template = \"Cavalerie\"\n\
\t\tforce_equipment_variants = { infantry_equipment_1 = { owner = \"BEL\" } }\n\t}\n\
\tdivision = {\n\t\tdivision_name = { is_name_ordered = yes }\n\t\tlocation = 516\n\t\tdivision_template = \"Cavalerie\"\n\t}\n}\n\
instant_effect = {\n\tadd_equipment_production = {\n\t\tequipment = {\n\t\t\ttype = infantry_equipment_1\n\t\t\tcreator = \"BEL\"\n\t\t}\n\
\t\trequested_factories = 2\n\t\tprogress = 0.52\n\t\tefficiency = 100\n\t\tindustrial_manufacturer = mio:BEL_fn_herstal_organization\n\t}\n\
\tIF = {\n\t\tlimit = { has_dlc = \"By Blood Alone\" }\n\t\tadd_equipment_production = {\n\t\t\tequipment = { type = small_plane_airframe_0 creator = \"BEL\" version_name = \"Fox\" }\n\
\t\t\trequested_factories = 1\n\t\t\tprogress = 0.1\n\t\t}\n\t\tELSE = {\n\t\t\tadd_equipment_production = {\n\
\t\t\t\tequipment = { type = fighter_equipment_0 creator = \"BEL\" }\n\t\t\t\trequested_factories = 1\n\t\t\t\tprogress = 0.1\n\t\t\t}\n\t\t}\n\t}\n}\n";

pub const BEL_1936_AIR_BBA: &str = "air_wings = {\n\t6 = {\n\
\t\tsmall_plane_airframe_0 = {\n\t\t\towner = \"BEL\"\n\t\t\tamount = 43\n\t\t\tcreator = ENG\n\t\t\tversion_name = \"Hawker Fury\"\n\t\t}\n\
\t\tname = \"2e Regiment\"\n\t\tace = { modifier = \"fighter_unique\" name = \"Jean\" surname = \"Offenberg\" callsign = \"Pyker\" }\n\
\t\tfighter_equipment_0 = { owner = \"BEL\" amount = 12 }\n\t}\n\t7 = {\n\
\t\tsmall_plane_airframe_0 = { owner = \"BEL\" amount = 5 }\n\t}\n}\n";

/// Writes the fixture install and returns its folder.
pub fn install(name: &str) -> PathBuf {
    let dir = common::temp_dir(name);
    common::write_tree(
        &dir,
        &[
            ("launcher-settings.json", r#"{ "rawVersion": "1.20.0.0" }"#),
            (
                "common/country_tags/00_countries.txt",
                "BEL = \"countries/Belgium.txt\"\nENG = \"countries/England.txt\"\n",
            ),
            (
                "history/states/6-Brabant.txt",
                "state = { id = 6 name = \"STATE_6\" history = { owner = BEL } provinces = { 516 6446 } }\n",
            ),
            (
                "history/states/7-Wallonia.txt",
                "state = { id = 7 name = \"STATE_7\" history = { owner = BEL } provinces = { 3516 } }\n",
            ),
            (
                "map/definition.csv",
                "0;0;0;0;land;false;unknown;0\n516;1;2;3;land;true;urban;1\n6446;4;5;6;land;false;plains;1\n\
                 3516;7;8;9;land;false;forest;1\n9000;7;8;9;sea;true;ocean;0\n",
            ),
            ("map/continent.txt", "continents = {\n\teurope\n}\n"),
            (
                "common/units/infantry.txt",
                "sub_units = {\n\tinfantry = { group = infantry combat_width = 2 }\n\
                 \tbicycle_battalion = { group = infantry }\n}\n",
            ),
            (
                "common/units/support.txt",
                "sub_units = {\n\tengineer = { group = support }\n\trecon = { group = support }\n\
                 \tartillery_brigade = { group = combat_support }\n\tarmored_car = { group = mobile }\n}\n",
            ),
            (
                "common/units/air.txt",
                "sub_units = {\n\tfighter = { sprite = fighter }\n}\n",
            ),
            (
                "common/units/equipment/infantry.txt",
                "equipments = {\n\tinfantry_equipment = { year = 1918 }\n\
                 \tinfantry_equipment_1 = { archetype = infantry_equipment }\n\
                 \tarmored_car_equipment_1 = { }\n\tfighter_equipment_0 = { }\n\
                 \tsmall_plane_airframe_0 = { }\n\tlight_tank_chassis_1 = { }\n}\n",
            ),
            (
                "common/technologies/infantry.txt",
                "technologies = {\n\
                 \tarmored_car1 = {\n\t\tenable_subunits = { armored_car }\n\
                 \t\tallow_branch = { has_dlc = \"La Resistance\" }\n\
                 \t\tpath = { leads_to_tech = armored_car2 research_cost_coeff = 1 }\n\t}\n\
                 \tarmored_car2 = { enable_equipments = { armored_car_equipment_1 } }\n\
                 \tbicycle_infantry = { allow = { always = no } enable_subunits = { bicycle_battalion } }\n\
                 \ttech_recon = { allow = { OR = { has_dlc = \"La Resistance\" always = yes } } enable_subunits = { recon } }\n\
                 \ttech_recon_dlc = { allow = { has_dlc = \"La Resistance\" } enable_subunits = { recon } }\n}\n",
            ),
            ("history/countries/BEL - Belgium.txt", BEL_HISTORY),
            ("history/units/BEL_WW_1936_lar.txt", BEL_WW_1936_LAR),
            (
                "history/units/BEL_1936.txt",
                "division_template = { name = \"Old\" regiments = { infantry = { x = 0 y = 0 } } }\n",
            ),
            ("history/units/BEL_1936_air_bba.txt", BEL_1936_AIR_BBA),
            (
                "history/units/BEL_WW_1939.txt",
                "division_template = { name = \"Later\" regiments = { infantry = { x = 0 y = 0 } } }\n\
                 units = { division = { location = 516 division_template = \"Later\" } }\n",
            ),
            (
                "dlc_metadata/dlc_info/00_dlc_info.txt",
                "dlcs = {\n\tdlc022 = { name = \"Gotterdammerung\" }\n\tdlc023 = { name = \"La Resistance\" }\n\
                 \tdlc024 = { name = \"By Blood Alone\" }\n\tdlc025 = { name = \"Man the Guns\" }\n}\n",
            ),
        ],
    );
    dir
}

/// The fixture install, written once per test process.
pub fn shared_install() -> &'static PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| install("army-install"))
}

/// Game data of the fixture install (`_name`: kept for readability).
pub fn game(_name: &str) -> GameData {
    static DATA: std::sync::OnceLock<GameData> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        march_hoi4::Hoi4Pack::bundled()
            .unwrap()
            .load_game(Some(shared_install()))
            .unwrap()
    })
    .clone()
}

pub use common::Compiled;

/// Checks and generates `src` like `march build` with `game` and the
/// mod's `requires_dlc`.
pub fn compile(src: &str, game: GameData, requires_dlc: &[&str]) -> Build {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let (pack_lib, lib_diags) = march_sema::load_pack_lib(&pack, FileId(80));
    assert!(lib_diags.is_empty(), "{lib_diags:#?}");
    let (ast, syntax) = march_syntax::parse(FileId(0), src);
    assert!(syntax.is_empty(), "{syntax:#?}");
    let build = march_ir::BuildContext {
        requires_dlc: requires_dlc.iter().map(|s| s.to_string()).collect(),
        dlc_objects: game.dlc_objects(),
        game_data: !game.objects.is_empty(),
    };
    let input = march_sema::CheckInput {
        mod_id: "m".into(),
        files: vec![march_sema::SourceInput {
            path: "src/main.march".into(),
            module: "main".into(),
            file: FileId(0),
            source: src.into(),
            ast,
            origin: march_project::naming::NameOrigin::Own,
        }],
        pack_lib,
        libraries: Vec::new(),
        variant: march_sema::Variant::default(),
        game,
        ids: march_project::ids::IdRegistry::default(),
        icons: Vec::new(),
    };
    let checked = march_sema::check(&input, &pack);
    let mut diagnostics = checked.diagnostics.clone();
    let mut files = std::collections::BTreeMap::new();
    let mut patches = Vec::new();
    if !diagnostics.iter().any(|d| d.severity == Severity::Error) {
        let code = march_codegen::CodegenInput {
            build: build.clone(),
            ..checked.codegen_input("m")
        };
        let output = march_codegen::generate(&code, &checked.construct_registry(), &pack);
        diagnostics.extend(output.diagnostics);
        for f in output.files {
            files.insert(f.path, String::from_utf8(f.bytes).unwrap());
        }
        // The build doesn't apply setup patches yet (track B): run the
        // setup hook again for them.
        for item in &code.items {
            if let march_codegen::Item::Decl { decl, loc } = item
                && decl.construct == "setup"
            {
                let input = march_ir::LoweringInput {
                    decl: decl.clone(),
                    loc: loc.clone(),
                    mod_id: "m".into(),
                    build: build.clone(),
                };
                if let Ok(out) = pack.hook("setup").unwrap().lower(&input) {
                    patches.extend(out.patches);
                }
            }
        }
    }
    Build {
        out: Compiled { files, diagnostics },
        patches,
    }
}

/// A compiled source and the changes its setups make to game files.
pub struct Build {
    pub out: Compiled,
    pub patches: Vec<march_ir::ir::FilePatch>,
}

impl std::ops::Deref for Build {
    type Target = Compiled;
    fn deref(&self) -> &Compiled {
        &self.out
    }
}

/// Applies a country file patch to `text` like the build does (contract 2
/// §8.1): each step's op, then carry-forward of its `carry` paths.
pub fn apply_patch(text: &str, patch: &march_ir::ir::FilePatch) -> String {
    use march_pdx::patch::{apply, drop_later_resets};
    let (mut nodes, diags) = march_pdx::reader::read_script_verbatim(text, FileId(0));
    assert!(diags.is_empty(), "{diags:?}");
    let all = march_gamepack::start::DlcSet::all(&[]);
    let cond = march_hoi4::army::DlcCond::new(all);
    for step in &patch.steps {
        assert!(step.within.is_empty(), "country file steps are top level");
        apply(&mut nodes, std::slice::from_ref(&step.op), &cond);
        let from = step.carry_from.clone().unwrap_or_else(|| "0.1.1".into());
        for path in &step.carry {
            drop_later_resets(&mut nodes, path, &from);
        }
    }
    march_pdx::write_script(&nodes)
}
