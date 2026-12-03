//! Ideologies (language gaps 2, Track C; packs/hoi4/lib/ideology.march):
//! new ones and changes to the game's, compared with the shape of the 1.20
//! game's common/ideologies/00_ideologies.txt (`ideologies = { democratic
//! = { types = { conservatism = { } … } color = { 0 0 255 } rules = {
//! can_puppet = no … } … } }`) and its localisation (`democratic`,
//! `democratic_noun`, `democratic_desc`, `democratic_drift`, …).
//!
//! Where a new ideology goes is the pack's `[ideologies] own_file`
//! (pack.toml): both values are tested.

mod common;

use common::{Compiled, compile_files_with_pack, temp_dir, write_tree};
use march_build::build::CheckEnv;
use march_build::game_patch::patched_files;
use march_gamepack::{GameData, GameObject, GamePack};
use march_hoi4::Hoi4Pack;
use march_ir::ir::PatchTarget;
use std::path::{Path, PathBuf};

const MONARCHISM: &str = r#"ideology Monarchism {
    name = "Monarchist"
    noun = "Monarchism"
    desc = "Royal Rule"
    colour = rgb(130, 60, 160)
    rules {
        canCreateFactions = true
        canPuppet = true
        canSendVolunteers = false
    }
    modifiers { stability = 5% }
    canCollaborate = true
    warImpactOnWorldTension = 0.5
    ai = fascist
    factionNames = ["Crown League"]
    subIdeology absoluteMonarchy {
        name = "Absolute Monarchy"
        desc = "The crown rules alone."
    }
    subIdeology constitutionalMonarchy {
        name = "Constitutional Monarchy"
        canBeRandomlySelected = false
    }
    party BEL {
        name = "Royalists"
        long = "Royalist Party of Belgium"
    }
}
"#;

const EXTEND: &str = r#"extend ideology democratic {
    colour = rgb(10, 20, 30)
    rules { canPuppet = true; canCreateFactions = false }
    modifiers { stability = 2% }
    subIdeology rexism {
        name = "Rexism"
        desc = "Léon Degrelle's movement."
    }
}
"#;

/// The game's file, cut down (same layout as 1.20's).
const GAME_IDEOLOGIES: &str = "ideologies = {\n\
\tdemocratic = {\n\
\t\ttypes = {\n\
\t\t\tconservatism = {\n\t\t\t}\n\
\t\t\tliberalism = {\n\t\t\t}\n\
\t\t}\n\
\t\tcolor = { 0 0 255 }\n\
\t\trules = {\n\
\t\t\tcan_puppet = no\n\
\t\t\tcan_lower_tension = yes\n\
\t\t}\n\
\t\tmodifiers = {\n\
\t\t\tgenerate_wargoal_tension = 0.5\n\
\t\t}\n\
\t\tai_democratic = yes\n\
\t}\n\
\tfascism = {\n\
\t\ttypes = {\n\
\t\t\tnazism = {\n\t\t\t}\n\
\t\t\trexism_game = {\n\t\t\t}\n\
\t\t}\n\
\t\tcolor = { 150 75 0 }\n\
\t\tai_fascist = yes\n\
\t}\n\
}\n";

/// A game install holding only common/ideologies/00_ideologies.txt.
fn install(name: &str) -> PathBuf {
    let dir = temp_dir(name);
    write_tree(
        &dir,
        &[("common/ideologies/00_ideologies.txt", GAME_IDEOLOGIES)],
    );
    dir
}

fn objects(names: &[&str]) -> Vec<GameObject> {
    names
        .iter()
        .map(|n| GameObject {
            id: (*n).into(),
            name: (*n).into(),
            props: Default::default(),
        })
        .collect()
}

/// The game data of [`GAME_IDEOLOGIES`] (as `game_enums.rs` reads it).
fn game() -> GameData {
    let mut game = GameData::default();
    game.objects
        .insert("PartyIdeology".into(), objects(&["democratic", "fascism"]));
    game.objects.insert(
        "SubIdeology".into(),
        objects(&["conservatism", "liberalism", "nazism", "rexism_game"]),
    );
    game
}

/// Copies the files of `from` below `to`.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

/// The bundled pack with `[ideologies] own_file` set to `own_file` in its
/// pack.toml (a copy of packs/hoi4).
fn pack(own_file: bool) -> Hoi4Pack {
    let bundled = Hoi4Pack::bundled_root();
    let text = std::fs::read_to_string(bundled.join("pack.toml")).unwrap();
    assert!(text.contains("[ideologies]\nown_file = false\n"), "{text}");
    if !own_file {
        return Hoi4Pack::bundled().unwrap();
    }
    let dir = temp_dir("ideology-pack");
    copy_dir(&bundled, &dir);
    std::fs::write(
        dir.join("pack.toml"),
        text.replace(
            "[ideologies]\nown_file = false\n",
            "[ideologies]\nown_file = true\n",
        ),
    )
    .unwrap();
    Hoi4Pack::from_dir(&dir).unwrap()
}

fn compile_in(pack: &Hoi4Pack, src: &str) -> Compiled {
    compile_files_with_pack(pack, &[("main", src)], game(), Vec::new())
}

fn compile(src: &str) -> Compiled {
    compile_in(&pack(false), src)
}

/// The game files the build writes for `out`'s patches against `install`.
fn patched(pack: &Hoi4Pack, out: &Compiled, install: &Path) -> Vec<(String, String)> {
    let env = CheckEnv {
        game_install: Some(install.to_owned()),
        ..CheckEnv::default()
    };
    let (files, diags) = patched_files(&out.patches, pack, &env);
    assert!(diags.is_empty(), "{diags:#?}");
    files
        .into_iter()
        .map(|(p, b)| (p, String::from_utf8(b).unwrap()))
        .collect()
}

/// Whitespace-insensitive text (`a = {\n\tb = c\n}` → `a = { b = c }`).
fn squash(text: &str) -> String {
    text.lines()
        .filter(|l| !l.starts_with("# "))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

const MONARCHISM_ENTRY: &str = "m__Monarchism = { types = { m__absoluteMonarchy = { } \
     m__constitutionalMonarchy = { can_be_randomly_selected = no } } \
     dynamic_faction_names = { \"m__Monarchism_faction_1\" } color = { 130 60 160 } \
     rules = { can_create_factions = yes can_puppet = yes can_send_volunteers = no } \
     war_impact_on_world_tension = 0.5 faction_impact_on_world_tension = 0.1 \
     can_collaborate = yes modifiers = { stability_factor = 0.05 } ai_fascist = yes }";

fn assert_loc(out: &Compiled, want: &[(&str, &str)]) {
    let loc = out.file("localisation/english/m_l_english.yml");
    for (key, text) in want {
        let line = format!(" {key}:0 \"{text}\"\n");
        assert!(loc.contains(&line), "missing {line:?} in\n{loc}");
    }
}

/// `own_file = false` (the pack's default): the new ideology is added to
/// the game's 00_ideologies.txt (everything else kept), with its
/// localisation and its icon sprite.
#[test]
fn new_ideology_writes_entry_loc_and_icon() {
    let pack = pack(false);
    let out = compile_in(&pack, MONARCHISM);
    out.assert_clean();
    assert!(
        !out.files
            .keys()
            .any(|p| p.starts_with("common/ideologies/")),
        "{:?}",
        out.files.keys()
    );
    assert_eq!(out.patches.len(), 1);
    assert_eq!(
        out.patches[0].target,
        PatchTarget::File("common/ideologies/00_ideologies.txt".into())
    );
    let install = install("new-ideology");
    let files = patched(&pack, &out, &install);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "common/ideologies/00_ideologies.txt");
    let text = squash(&files[0].1);
    assert!(text.contains(MONARCHISM_ENTRY), "{text}");
    // The game's ideologies are kept as they were, before the new one.
    let game = squash(GAME_IDEOLOGIES);
    let game_body = game.strip_suffix(" }").unwrap();
    assert!(text.starts_with(game_body), "{text}");
    assert_loc(
        &out,
        &[
            ("m__Monarchism", "Monarchist"),
            ("m__Monarchism_noun", "Monarchism"),
            ("m__Monarchism_desc", "Royal Rule"),
            ("m__Monarchism_drift", "Daily Monarchism Support"),
            (
                "m__Monarchism_acceptance",
                "Acceptance of Monarchist Diplomacy",
            ),
            (
                "m__Monarchism_drift_from_guarantees",
                "Foreign Monarchism Growth from Guarantees",
            ),
            ("m__Monarchism_faction_1", "Crown League"),
            ("m__absoluteMonarchy", "Absolute Monarchy"),
            ("m__absoluteMonarchy_desc", "The crown rules alone."),
            ("m__constitutionalMonarchy", "Constitutional Monarchy"),
            ("BEL_m__Monarchism_party", "Royalists"),
            ("BEL_m__Monarchism_party_long", "Royalist Party of Belgium"),
        ],
    );

    // icons/ideologies/Monarchism.png → the game's sprite name.
    let spec = pack.asset_spec().unwrap();
    let img = image::RgbaImage::new(4, 4);
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let images = vec![march_assets::SourceImage {
        path: "ideologies/Monarchism.png".into(),
        file: march_diagnostics::FileId(1),
        bytes: png,
    }];
    let (icons, diags) = march_assets::icons::build_icons(&spec.icons, "m", &images);
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(
        icons.textures[0].path,
        "gfx/interface/ideologies/m/m__Monarchism.dds"
    );
    let gfx = icons
        .gfx
        .iter()
        .find(|f| f.path == "interface/m_ideologies.gfx")
        .expect("interface/m_ideologies.gfx");
    let text = march_pdx::write_script(&gfx.nodes);
    assert!(
        text.contains("name = \"GFX_ideology_m__Monarchism_group\""),
        "{text}"
    );
}

/// `own_file = true`: new ideologies go to the mod's own file (merged in
/// one `ideologies = { … }`); only `extend ideology` patches the game's.
#[test]
fn own_file_mode_writes_new_ideologies_to_the_mods_file() {
    let pack = pack(true);
    let src = format!(
        "{MONARCHISM}\nideology Agrarianism {{\n name = \"Agrarian\"\n colour = rgb(0, 128, 0)\n \
         subIdeology ruralism {{ name = \"Ruralism\" }}\n}}\n{EXTEND}"
    );
    let out = compile_in(&pack, &src);
    out.assert_clean();
    let own = squash(out.file("common/ideologies/m_ideologies.txt"));
    assert!(own.starts_with("ideologies = { m__Monarchism = {"), "{own}");
    assert!(own.contains(MONARCHISM_ENTRY), "{own}");
    assert!(
        own.contains("m__Agrarianism = { types = { m__ruralism = { } }"),
        "{own}"
    );
    assert_eq!(own.matches("ideologies = {").count(), 1, "{own}");
    // Only the extend patches the game's file.
    assert_eq!(out.patches.len(), 1);
    let files = patched(&pack, &out, &install("own-file"));
    assert_eq!(files.len(), 1);
    let text = squash(&files[0].1);
    assert!(!text.contains("m__Monarchism"), "{text}");
    assert!(text.contains("m__rexism = {"), "{text}");
}

/// `extend ideology democratic { … }`: the sub-ideology is added to its
/// `types`, the named rules and modifiers are set, the colour replaced;
/// every other key (and the other ideologies) is kept.
#[test]
fn extend_adds_a_sub_ideology_and_keeps_the_rest() {
    let pack = pack(false);
    let out = compile_in(&pack, EXTEND);
    out.assert_clean();
    assert_eq!(out.patches.len(), 1);
    let files = patched(&pack, &out, &install("extend"));
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "common/ideologies/00_ideologies.txt");
    let want = "ideologies = { democratic = { types = { conservatism = { } liberalism = { } \
                m__rexism = { } } color = { 10 20 30 } rules = { can_puppet = yes \
                can_lower_tension = yes can_create_factions = no } modifiers = { \
                generate_wargoal_tension = 0.5 stability_factor = 0.02 } ai_democratic = yes } \
                fascism = { types = { nazism = { } rexism_game = { } } color = { 150 75 0 } \
                ai_fascist = yes } }";
    assert_eq!(squash(&files[0].1), want);
    assert_loc(
        &out,
        &[
            ("m__rexism", "Rexism"),
            ("m__rexism_desc", "Léon Degrelle's movement."),
        ],
    );
}

/// A new ideology and an `extend` of a game ideology in the default mode:
/// one patched 00_ideologies.txt with both.
#[test]
fn new_and_extended_ideologies_share_one_file() {
    let pack = pack(false);
    let out = compile_in(&pack, &format!("{EXTEND}\n{MONARCHISM}"));
    out.assert_clean();
    assert_eq!(out.patches.len(), 2);
    let files = patched(&pack, &out, &install("shared"));
    assert_eq!(files.len(), 1, "{files:?}");
    let text = squash(&files[0].1);
    assert!(text.contains("m__rexism = { }"), "{text}");
    assert!(text.contains(MONARCHISM_ENTRY), "{text}");
}

/// Review Focus 4: a setup rules with the new ideology and gives it a
/// popularity; the generated id is what the country file gets.
#[test]
fn setup_can_rule_with_a_new_ideology() {
    let src = format!(
        "{MONARCHISM}\nsetup BEL {{\n politics {{\n  ruling = Monarchism\n  \
         popularity {{ Monarchism = 30%; democratic = 70% }}\n }}\n}}\n"
    );
    let out = compile(&src);
    out.assert_clean();
    let setup = out
        .patches
        .iter()
        .find(|p| p.target == PatchTarget::Country("BEL".into()))
        .expect("BEL's setup");
    let ops: Vec<String> = setup.steps.iter().map(|s| format!("{:?}", s.op)).collect();
    for want in [
        r#"Set { path: ["set_politics", "ruling_party"], value: Ident("m__Monarchism") }"#,
        r#"Set { path: ["set_popularities", "m__Monarchism"], value: Int(30) }"#,
        r#"Set { path: ["set_popularities", "democratic"], value: Int(70) }"#,
    ] {
        assert!(ops.iter().any(|o| o == want), "no {want} in {ops:#?}");
    }
}

/// `hasGovernment(Monarchism)` / `government == Monarchism` take the mod's
/// ideology; a country leader takes its sub-ideology.
#[test]
fn has_government_accepts_the_mod_ideology() {
    let src = format!(
        "{MONARCHISM}\nspirit Crown for BEL {{\n name = \"Crown\"\n \
         available (hasGovernment(Monarchism) || government == Monarchism)\n}}\n\
         character King for BEL {{\n name = \"King\"\n \
         countryLeader {{ ideology = absoluteMonarchy }}\n}}\n"
    );
    let out = compile(&src);
    out.assert_clean();
    let ideas = out.file("common/ideas/m_ideas.txt");
    assert_eq!(
        ideas.matches("has_government = m__Monarchism").count(),
        2,
        "{ideas}"
    );
    let chars = out.file("common/characters/m_BEL.txt");
    assert!(chars.contains("ideology = m__absoluteMonarchy"), "{chars}");
}

/// E1361: a new ideology or sub-ideology named like one of the game's
/// (its MARCH name would hide the game's in the mod, its key may clash).
#[test]
fn duplicate_sub_ideology_is_e1361() {
    for src in [
        "extend ideology democratic {\n subIdeology rexism_game { name = \"R\" }\n}\n",
        "ideology Royal {\n name = \"R\"\n colour = rgb(1, 2, 3)\n \
         subIdeology nazism { name = \"N\" }\n}\n",
        "ideology Royal {\n name = \"R\"\n colour = rgb(1, 2, 3)\n \
         @id(\"liberalism\") subIdeology lib { name = \"L\" }\n}\n",
        "ideology fascism {\n name = \"F\"\n colour = rgb(1, 2, 3)\n \
         subIdeology f { name = \"F\" }\n}\n",
    ] {
        let out = compile(src);
        assert!(
            out.codes().contains(&"E1361"),
            "{src}: {:#?}",
            out.diagnostics
        );
    }
}

#[test]
fn missing_colour_is_e1360() {
    for colour in ["", "colour = rgb(300, 0, 0)\n", "colour = [1, 2]\n"] {
        let out = compile(&format!(
            "ideology Royal {{\n name = \"R\"\n {colour} subIdeology royal {{ name = \"R\" }}\n}}\n"
        ));
        assert!(
            out.codes().contains(&"E1360"),
            "{colour}: {:?}",
            out.codes()
        );
    }
    let out = compile("extend ideology democratic {\n colour = rgb(1, 2, 256)\n}\n");
    assert!(out.codes().contains(&"E1360"), "{:?}", out.codes());
}

#[test]
fn unknown_rule_is_e1362() {
    let out = compile(
        "ideology Royal {\n name = \"R\"\n colour = rgb(1, 2, 3)\n \
         rules { canMakeFactions = true }\n subIdeology royal { name = \"R\" }\n}\n",
    );
    let d = out
        .diagnostics
        .iter()
        .find(|d| d.code == "E1362")
        .unwrap_or_else(|| panic!("{:#?}", out.diagnostics));
    assert!(d.message.contains("canMakeFactions"), "{}", d.message);
    assert!(
        d.help
            .as_deref()
            .unwrap_or("")
            .contains("canCreateFactions"),
        "{d:?}"
    );
    // The game key is not the MARCH name.
    let out = compile("extend ideology democratic {\n rules { can_puppet = true }\n}\n");
    assert!(out.codes().contains(&"E1362"), "{:?}", out.codes());
}

#[test]
fn ideology_without_sub_ideology_is_w1360() {
    let out = compile("ideology Royal {\n name = \"R\"\n colour = rgb(1, 2, 3)\n}\n");
    out.assert_clean();
    assert!(out.codes().contains(&"W1360"), "{:?}", out.codes());
    let out = compile(MONARCHISM);
    assert!(!out.codes().contains(&"W1360"), "{:?}", out.codes());
}

/// The installed game: its ideology keys and rules are the ones the hook
/// knows, and patching the real 00_ideologies.txt with an `extend` and a
/// new ideology changes only what they say (the rest is the game's file
/// as the same writer writes it).
#[test]
#[ignore = "needs an installed game"]
fn real_game_ideology_round_trip() {
    use march_diagnostics::FileId;
    let Some(install) = common::real_install() else {
        eprintln!("skipped: no game install found");
        return;
    };
    let pack = Hoi4Pack::bundled().unwrap();
    let game = pack.load_game(Some(&install)).unwrap();
    let path = install.join("common/ideologies/00_ideologies.txt");
    let original = std::fs::read_to_string(&path).unwrap();
    let (nodes, _) =
        march_pdx::reader::read_script_verbatim(original.trim_start_matches('\u{feff}'), FileId(0));

    // Every rule the game writes is one of `IdeologyRule`'s; every key of
    // an ideology is one the hook writes.
    let rules: Vec<String> = pack
        .data()
        .enums
        .iter()
        .find(|e| e.name == "IdeologyRule")
        .unwrap()
        .values
        .iter()
        .map(|(_, g)| g.clone())
        .collect();
    let known = march_hoi4::IDEOLOGY_KEYS;
    let block = |v: &march_pdx::PdxValue| match v {
        march_pdx::PdxValue::Block(b) => b.clone(),
        _ => Vec::new(),
    };
    let ideologies = block(&nodes.iter().find(|n| n.key == "ideologies").unwrap().value);
    assert!(ideologies.len() >= 4);
    for ideology in &ideologies {
        for key in block(&ideology.value) {
            assert!(
                known.contains(&key.key.as_str()),
                "{}: {}",
                ideology.key,
                key.key
            );
            if key.key == "rules" {
                for r in block(&key.value) {
                    assert!(rules.contains(&r.key), "rule {}", r.key);
                }
            }
        }
    }
    let game_ideologies: Vec<&str> = game.objects["PartyIdeology"]
        .iter()
        .map(|o| o.id.as_str())
        .collect();
    assert_eq!(
        game_ideologies,
        ["democratic", "communism", "fascism", "neutrality"]
    );
    assert!(game.objects["SubIdeology"].iter().any(|o| o.id == "rexism"));

    let src = format!(
        "{MONARCHISM}\nextend ideology democratic {{\n rules {{ canPuppet = true }}\n \
         subIdeology christianDemocracy {{ name = \"Christian Democracy\" }}\n}}\n"
    );
    let out = compile_files_with_pack(&pack, &[("main", &src)], game, Vec::new());
    out.assert_clean();
    let files = patched(&pack, &out, &install);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "common/ideologies/00_ideologies.txt");
    let ours: Vec<&str> = files[0]
        .1
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.starts_with("# Patched by MARCH") && !l.starts_with("# Rebuild after"))
        .collect();
    let theirs = march_pdx::write_script(&nodes);
    let theirs: Vec<&str> = theirs.lines().collect();
    // Line by line: the game's lines in order, with ours added in between;
    // only `can_puppet = no` → `yes` changed.
    let mut changed = Vec::new();
    let mut added = Vec::new();
    let mut i = 0;
    for line in &ours {
        if i < theirs.len() && *line == theirs[i] {
            i += 1;
        } else if i < theirs.len()
            && theirs[i].trim() == "can_puppet = no"
            && line.trim() == "can_puppet = yes"
        {
            changed.push(*line);
            i += 1;
        } else {
            added.push(line.trim());
        }
    }
    assert_eq!(
        i,
        theirs.len(),
        "game lines missing after {:?}",
        theirs.get(i)
    );
    assert_eq!(changed.len(), 1, "{changed:?}");
    let added = added.join(" ");
    assert!(added.starts_with("m__christianDemocracy = { }"), "{added}");
    assert!(added.contains(MONARCHISM_ENTRY), "{added}");
}
