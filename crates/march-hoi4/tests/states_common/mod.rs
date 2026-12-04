//! Shared by the state tests (Studio part 5): game data and checking.
#![allow(dead_code)]

use march_diagnostics::{Diagnostic, FileId, Severity};
use march_gamepack::{GameData, GameObject};
use march_ir::ir::{IrDecl, IrLoc};

pub fn obj(id: &str, props: &[(&str, &str)]) -> GameObject {
    GameObject {
        id: id.into(),
        name: id.into(),
        props: props
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

/// Countries BEL, NED and GER, `states` (id, its provinces), the
/// `provinces` (id, lake), terrain, state categories, buildings and
/// resources.
pub fn game_with(states: &[(u32, &[u32])], provinces: &[(u32, bool)]) -> GameData {
    let mut g = GameData {
        version: Some("1.99".into()),
        ..GameData::default()
    };
    let o = &mut g.objects;
    o.insert(
        "Country".into(),
        vec![obj("BEL", &[]), obj("NED", &[]), obj("GER", &[])],
    );
    o.insert(
        "State".into(),
        states
            .iter()
            .map(|(i, _)| obj(&i.to_string(), &[("owner", "BEL")]))
            .collect(),
    );
    if !provinces.is_empty() {
        o.insert(
            "Province".into(),
            provinces
                .iter()
                .map(|(p, lake)| {
                    let state = states
                        .iter()
                        .find(|(_, ps)| ps.contains(p))
                        .map(|(s, _)| s.to_string())
                        .unwrap_or_default();
                    let mut props = vec![("state", state.as_str())];
                    if *lake {
                        props.push(("lake", "yes"));
                    }
                    obj(&p.to_string(), &props)
                })
                .collect(),
        );
    }
    o.insert(
        "Terrain".into(),
        ["plains", "forest", "hills", "lakes"]
            .iter()
            .map(|t| obj(t, &[]))
            .collect(),
    );
    o.insert(
        "StateCategory".into(),
        vec![obj("rural", &[]), obj("city", &[])],
    );
    o.insert(
        "Building".into(),
        ["infrastructure", "naval_base", "arms_factory", "air_base"]
            .iter()
            .map(|t| obj(t, &[]))
            .collect(),
    );
    o.insert("Resource".into(), vec![obj("steel", &[])]);
    g
}

/// What [`check`] gives back.
pub struct Checked {
    /// Top-level declarations with the checker's localisation of each.
    pub decls: Vec<(IrDecl, Vec<IrLoc>)>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Checks the files (`(module, text)`) with the bundled pack and `game`.
pub fn check(files: &[(&str, &str)], game: GameData) -> Checked {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let (pack_lib, lib_diags) = march_sema::load_pack_lib(&pack, FileId(80));
    assert!(lib_diags.is_empty(), "{lib_diags:#?}");
    let files = files
        .iter()
        .enumerate()
        .map(|(i, (module, src))| {
            let (ast, syntax) = march_syntax::parse(FileId(i as u32), src);
            assert!(syntax.is_empty(), "{syntax:#?}");
            march_sema::SourceInput {
                path: format!("src/{module}.march"),
                module: (*module).into(),
                file: FileId(i as u32),
                source: (*src).into(),
                ast,
                origin: march_project::naming::NameOrigin::Own,
            }
        })
        .collect();
    let input = march_sema::CheckInput {
        mod_id: "m".into(),
        files,
        pack_lib,
        libraries: Vec::new(),
        variant: march_sema::Variant::default(),
        game,
        ids: march_project::ids::IdRegistry::default(),
        icons: Vec::new(),
    };
    let out = march_sema::check(&input, &pack);
    let decls = out
        .items
        .iter()
        .filter_map(|i| match i {
            march_codegen::Item::Decl { decl, loc, .. } => Some((decl.clone(), loc.clone())),
            _ => None,
        })
        .collect();
    Checked {
        decls,
        diagnostics: out.diagnostics.clone(),
    }
}

pub fn errors(diags: &[Diagnostic]) -> Vec<&Diagnostic> {
    diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

#[track_caller]
pub fn clean(diags: &[Diagnostic]) {
    assert!(errors(diags).is_empty(), "{diags:#?}");
}

pub fn codes(diags: &[Diagnostic]) -> Vec<&'static str> {
    diags.iter().map(|d| d.code).collect()
}

pub fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("march-hoi4-st-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `files` (relative path, content) below `root`, creating folders.
pub fn write_tree(root: &std::path::Path, files: &[(&str, &[u8])]) {
    for (rel, bytes) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

fn colour(p: u32) -> [u8; 3] {
    [(p % 251) as u8, (p / 251 % 251) as u8, 7]
}

/// The provinces of the fake map, by pixel (rows from the top; 0 sea).
///
/// ```text
/// 516  516  3576 3576 6446 6446 6560 9000
/// 516  516  3576 3576 6446 6446 6560 9000
/// 11506 11506 11506 11506 12000 12000 9000 9000
/// ```
/// 9000 is sea, 12000 a lake in no state.
pub const ROWS: [[u32; 8]; 3] = [
    [516, 516, 3576, 3576, 6446, 6446, 6560, 9000],
    [516, 516, 3576, 3576, 6446, 6446, 6560, 9000],
    [11506, 11506, 11506, 11506, 12000, 12000, 9000, 9000],
];

pub const FLANDERS: &str = "state = {
	id = 6
	name = \"STATE_6\" # Flanders
	manpower = 2947700

	resources = {
		steel = 4
	}

	state_category = metropolis

	history = {
		owner = BEL
		add_core_of = BEL
		victory_points = {
			516 30
		}
		victory_points = {
			6560 5
		}
		buildings = {
			infrastructure = 3
			arms_factory = 3
			6560 = {
				naval_base = 3
			}
		}
		if = {
			limit = { has_dlc = \"La Resistance\" }
			victory_points = {
				6446 3
			}
		}
		1939.1.1 = {
			buildings = {
				6446 = {
					naval_base = 1
				}
			}
		}
	}

	provinces = {
		516 3576 6446 6560
	}

	local_supplies = 0.0
}
";

pub const HOLLAND: &str = "state = {
	id = 7
	name = \"STATE_7\"
	manpower = 100
	state_category = city
	history = {
		owner = NED
		add_core_of = NED
	}
	provinces = {
		11506
	}
}
";

/// `map/buildings.txt`: per state one `air_base` and two
/// `arms_factory`; a `bunker` per province; a floating harbour at sea
/// next to 6560. `z` counts rows from the bottom (3 rows).
pub const BUILDINGS: &str = "6;air_base;0.50;10.00;2.50;0.00;0
6;arms_factory;2.50;10.00;2.50;0.00;0
6;arms_factory;2.60;10.00;2.50;0.00;0
6;bunker;0.40;10.00;1.50;0.00;0
6;bunker;2.40;10.00;1.50;0.00;0
6;bunker;4.40;10.00;1.50;0.00;0
6;bunker;6.40;10.00;1.50;0.00;0
6;floating_harbor;7.50;10.00;2.50;0.00;9000
7;air_base;0.50;10.00;0.50;0.00;0
7;arms_factory;1.50;10.00;0.50;0.00;0
7;arms_factory;2.50;10.00;0.50;0.00;0
7;bunker;0.40;10.00;0.50;0.00;0
";

/// A small game install: the map above, states 6 (Flanders: 516 3576
/// 6446 6560) and 7 (Holland: 11506), `buildings.txt`, a supply area.
pub fn fake_install(name: &str) -> std::path::PathBuf {
    let dir = temp_dir(name);
    let image = march_map::RgbImage {
        width: 8,
        height: 3,
        pixels: ROWS.iter().flatten().map(|p| colour(*p)).collect(),
    };
    let bmp = march_map::write_bmp(&image);
    let mut definitions = String::from("0;0;0;0;land;false;unknown;0\n");
    for (p, kind, terrain) in [
        (516, "land", "plains"),
        (3576, "land", "plains"),
        (6446, "land", "forest"),
        (6560, "land", "urban"),
        (9000, "sea", "ocean"),
        (11506, "land", "plains"),
        (12000, "lake", "lakes"),
    ] {
        let [r, g, b] = colour(p);
        definitions.push_str(&format!("{p};{r};{g};{b};{kind};false;{terrain};1\n"));
    }
    write_tree(
        &dir,
        &[
            ("launcher-settings.json", br#"{ "rawVersion": "9.9.9" }"#),
            ("map/default.map", b"definitions = \"definition.csv\"\nprovinces = \"provinces.bmp\"\n"),
            ("map/provinces.bmp", &bmp),
            ("map/definition.csv", definitions.as_bytes()),
            ("map/buildings.txt", BUILDINGS.as_bytes()),
            (
                "map/supplyareas/1-SupplyArea.txt",
                b"supply_area={\n\tid=1\n\tname=\"SUPPLYAREA_1\"\n\tvalue=12\n\tstates={\n\t\t6 7\n\t}\n}\n",
            ),
            ("history/states/6-Flanders.txt", FLANDERS.as_bytes()),
            ("history/states/7-Holland.txt", HOLLAND.as_bytes()),
        ],
    );
    dir
}

/// Game data matching [`fake_install`].
pub fn fake_game() -> GameData {
    game_with(
        &[(6, &[516, 3576, 6446, 6560]), (7, &[11506])],
        &[
            (516, false),
            (3576, false),
            (6446, false),
            (6560, false),
            (11506, false),
            (12000, true),
        ],
    )
}

/// What [`build`] gives back.
pub struct Built {
    pub files: std::collections::BTreeMap<String, String>,
    pub patches: Vec<march_ir::ir::FilePatch>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Checks and generates `src` (module `map`, mod id `m`) with the game
/// files of `install`, as `march build` would.
pub fn build(src: &str, game: GameData, install: Option<&std::path::Path>) -> Built {
    use march_gamepack::GamePack;
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let (pack_lib, lib_diags) = march_sema::load_pack_lib(&pack, FileId(80));
    assert!(lib_diags.is_empty(), "{lib_diags:#?}");
    let (ast, syntax) = march_syntax::parse(FileId(0), src);
    assert!(syntax.is_empty(), "{syntax:#?}");
    let input = march_sema::CheckInput {
        mod_id: "m".into(),
        files: vec![march_sema::SourceInput {
            path: "src/map.march".into(),
            module: "map".into(),
            file: FileId(0),
            source: src.into(),
            ast,
            origin: march_project::naming::NameOrigin::Own,
        }],
        pack_lib,
        libraries: Vec::new(),
        variant: march_sema::Variant::default(),
        game: game.clone(),
        ids: march_project::ids::IdRegistry::default(),
        icons: Vec::new(),
    };
    let checked = march_sema::check(&input, &pack);
    let mut diagnostics = checked.diagnostics.clone();
    let mut files = std::collections::BTreeMap::new();
    let mut patches = Vec::new();
    if errors(&diagnostics).is_empty() {
        let mut cg = checked.codegen_input("m");
        let mut build = cg.build.clone();
        // As `march build` does (march_driver::add_numbered).
        let mut facts = game.facts(pack.hook_objects());
        for o in &checked.numbered {
            facts
                .entry(o.kind.clone())
                .or_default()
                .insert(o.number.to_string(), march_sema::numbered_props(o));
        }
        build.objects = std::sync::Arc::new(facts);
        build.game_files = march_ir::GameFiles::new(install.map(|p| p.to_path_buf()), Vec::new());
        cg.build = build;
        let output = march_codegen::generate(&cg, &checked.construct_registry(), &pack);
        diagnostics.extend(output.diagnostics);
        for f in output.files {
            files.insert(f.path, String::from_utf8(f.bytes).unwrap());
        }
        patches = output.patches;
    }
    Built {
        files,
        patches,
        diagnostics,
    }
}

/// A game state's file with the patches of that state applied (by id, or
/// by its file `history/states/<id>-…`), as the build applies them.
pub fn patched(text: &str, built: &Built, state: u32) -> String {
    use march_ir::ir::PatchTarget;
    let (mut nodes, _) = march_pdx::reader::read_script_verbatim(text, FileId(0));
    let ours = |t: &PatchTarget| match t {
        PatchTarget::State(id) => *id == state,
        PatchTarget::File(f) => f.starts_with(&format!("history/states/{state}-")),
        _ => false,
    };
    for p in built.patches.iter().filter(|p| ours(&p.target)) {
        march_build::game_patch::apply_file_patch(&mut nodes, p, &NoDlc);
    }
    march_pdx::write_script(&nodes)
}

pub struct NoDlc;

impl march_pdx::patch::CondEval for NoDlc {
    fn is_dlc_branch(&self, _limit: &[march_pdx::PdxNode]) -> bool {
        false
    }
    fn takes(&self, _limit: &[march_pdx::PdxNode]) -> bool {
        false
    }
}

/// `text` with every run of whitespace one space (blocks of numbers are
/// written one item per line).
pub fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
