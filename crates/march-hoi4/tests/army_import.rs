//! Reading the game's armies and "Edit the army" (import), on a small
//! hand-written install shaped like the 1.20 game's BEL files, and
//! (ignored) on the real install.

mod army_common;

use army_common::{BEL_HISTORY, compile, game, shared_install};
use march_diagnostics::FileId;
use march_gamepack::start::{
    ArmyStart, Bookmark, CountryStart, Date, DlcSet, StartData, StateStart,
};
use march_hoi4::army::{import_army, import_army_from_install, read_army_start, read_oob};
use march_pdx::PdxNode;
use std::path::{Path, PathBuf};

fn history() -> Vec<PdxNode> {
    march_pdx::reader::read_script(BEL_HISTORY, FileId(0)).0
}

fn all_dlc() -> DlcSet {
    DlcSet::all(&[
        "Gotterdammerung".into(),
        "La Resistance".into(),
        "By Blood Alone".into(),
        "Man the Guns".into(),
    ])
}

const DLC: [&str; 4] = [
    "Gotterdammerung",
    "La Resistance",
    "By Blood Alone",
    "Man the Guns",
];

#[test]
fn reads_bel_like_army() {
    let army = read_army_start(
        shared_install(),
        "BEL",
        &history(),
        Date(1936, 1, 1),
        &all_dlc(),
    )
    .expect("an army");
    let names: Vec<&str> = army.templates.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Division d'Infanterie", "Cavalerie"]);
    let inf = &army.templates[0];
    assert_eq!(
        inf.regiments,
        [
            vec!["infantry", "infantry"],
            vec!["infantry"],
            vec!["artillery_brigade"]
        ]
    );
    assert_eq!(inf.support, ["recon"]);
    assert_eq!(inf.names_group.as_deref(), Some("BEL_INF_01"));
    assert_eq!(
        army.templates[1].verbatim,
        ["template_counter = 93", "priority = 2"]
    );
    assert_eq!(army.verbatim.len(), 1);
    assert!(army.verbatim[0].starts_with("create_colonial_division_template"));

    assert_eq!(army.divisions.len(), 3);
    let d = &army.divisions[0];
    assert_eq!(
        (d.name.as_deref(), d.name_order, d.province),
        (None, Some(4), 6446)
    );
    assert_eq!((d.experience, d.equipment), (Some(0.2), Some(0.5)));
    assert_eq!(army.divisions[1].name.as_deref(), Some("1e Cavalerie"));
    assert!(army.divisions[1].verbatim[0].starts_with("force_equipment_variants"));
    assert_eq!(
        army.divisions[2].verbatim,
        ["division_name = {\n\tis_name_ordered = yes\n}"]
    );

    assert_eq!(army.production.len(), 2, "the all-DLC branch of the IF");
    let p = &army.production[0];
    assert_eq!(p.equipment, "infantry_equipment_1");
    assert_eq!(
        (p.factories, p.progress, p.efficiency),
        (2, Some(0.52), Some(100))
    );
    assert_eq!(
        p.manufacturer.as_deref(),
        Some("BEL_fn_herstal_organization")
    );
    assert_eq!(army.production[1].equipment, "small_plane_airframe_0");
    assert_eq!(army.production[1].variant.as_deref(), Some("Fox"));

    let w: Vec<(u32, &str, u32)> = army
        .air_wings
        .iter()
        .map(|w| (w.state, w.equipment.as_str(), w.amount))
        .collect();
    assert_eq!(
        w,
        [
            (6, "small_plane_airframe_0", 43),
            (6, "fighter_equipment_0", 12),
            (7, "small_plane_airframe_0", 5)
        ]
    );
    let first = &army.air_wings[0];
    assert_eq!(first.creator.as_deref(), Some("ENG"));
    assert_eq!(first.design.as_deref(), Some("Hawker Fury"));
    assert_eq!(first.name.as_deref(), Some("2e Regiment"));
    assert!(first.ace.as_deref().unwrap().contains("Offenberg"));
    assert_eq!(first.owner, None, "owner is the country itself");
}

#[test]
fn dlc_none_takes_else_branch() {
    let army = read_army_start(
        shared_install(),
        "BEL",
        &history(),
        Date(1936, 1, 1),
        &DlcSet::none(),
    )
    .unwrap();
    let names: Vec<&str> = army.templates.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Old"]);
    assert!(
        army.air_wings.is_empty(),
        "the legacy air file is missing here"
    );
}

#[test]
fn read_follows_bookmark_date() {
    let army = read_army_start(
        shared_install(),
        "BEL",
        &history(),
        Date(1939, 1, 1),
        &all_dlc(),
    )
    .unwrap();
    let names: Vec<&str> = army.templates.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Later"]);
    assert_eq!(
        army.air_wings.len(),
        3,
        "no 1939 air re-set: the 1936 one holds"
    );
}

/// A `StartData` reading only armies (Track B owns the full reader).
struct ArmyOnly(PathBuf);

impl StartData for ArmyOnly {
    fn dlcs(&self) -> Vec<String> {
        DLC.iter().map(|s| s.to_string()).collect()
    }
    fn bookmarks(&self) -> Vec<Bookmark> {
        Vec::new()
    }
    fn country_file(&self, _tag: &str) -> Option<PathBuf> {
        None
    }
    fn state_file(&self, _id: u32) -> Option<PathBuf> {
        None
    }
    fn read_country(&self, nodes: &[PdxNode], at: Date, dlc: &DlcSet) -> CountryStart {
        CountryStart {
            army: read_army_start(&self.0, "BEL", nodes, at, dlc),
            ..CountryStart::default()
        }
    }
    fn read_state(&self, _nodes: &[PdxNode], _at: Date, _dlc: &DlcSet) -> StateStart {
        StateStart::default()
    }
}

#[test]
fn import_renders_march() {
    let text = import_army(
        &ArmyOnly(shared_install().clone()),
        &history(),
        Date(1936, 1, 1),
    )
    .expect("an army");
    for line in [
        "army {",
        "    template DivisionDInfanterie {",
        "        name = \"Division d'Infanterie\"",
        "        regiments = [[infantry, infantry], [infantry], [artillery_brigade]]",
        "        support = [recon]",
        "        namesGroup = BEL_INF_01",
        "    template Cavalerie {",
        "            template_counter = 93",
        "        paradox {",
        "    division { template = DivisionDInfanterie; at = Province(6446); experience = 20%; equipment = 50%; nameOrder = 4 }",
        "    division \"1e Cavalerie\" {",
        "        ace {",
        "    production { equipment = infantry_equipment_1; factories = 2; progress = 52%; efficiency = 100; manufacturer = BEL_fn_herstal_organization }",
        "    production { equipment = small_plane_airframe_0; factories = 1; progress = 10%; design = \"Fox\" }",
    ] {
        assert!(
            text.lines().any(|l| l == line),
            "missing {line:?} in:\n{text}"
        );
    }
}

/// Reads the OOB files a build wrote back into an `ArmyStart`.
fn read_built(files: &std::collections::BTreeMap<String, String>, tag: &str) -> ArmyStart {
    let mut army = ArmyStart::default();
    for (path, text) in files {
        if path.starts_with("history/units/") {
            read_oob(
                &march_pdx::reader::read_script(text, FileId(0)).0,
                tag,
                &mut army,
            );
        }
    }
    army
}

/// Import → build → read gives back what the game's files read to.
fn round_trip(install: &Path, tag: &str, at: Date, game: march_gamepack::GameData, dlcs: &[&str]) {
    let path = march_hoi4::army::read::country_file(install, tag).expect("history file");
    let text = std::fs::read(&path).unwrap();
    let nodes = march_pdx::reader::read_script(&String::from_utf8_lossy(&text), FileId(0)).0;
    let all = DlcSet::all(&march_hoi4::army::read::known_dlcs(install));
    let original = read_army_start(install, tag, &nodes, at, &all).expect("an army");
    let src = import_army_from_install(install, tag, at)
        .unwrap()
        .replacen("army {", &format!("setup {tag} {{ army {{"), 1)
        + "}\n";
    let out = compile(&src, game, dlcs);
    out.assert_clean();
    let built = read_built(&out.files, tag);
    same(&built.templates, &original.templates, tag, "template");
    same(&built.divisions, &original.divisions, tag, "division");
    same(&built.air_wings, &original.air_wings, tag, "air wing");
    same(&built.production, &original.production, tag, "production");
    same(&built.verbatim, &original.verbatim, tag, "verbatim");
}

/// `built == original`, failing on the first part that differs.
fn same<T: PartialEq + std::fmt::Debug>(built: &[T], original: &[T], tag: &str, what: &str) {
    for (i, (b, o)) in built.iter().zip(original).enumerate() {
        assert_eq!(b, o, "{tag}: {what} {i} differs (left: built)");
    }
    assert_eq!(built.len(), original.len(), "{tag}: {what} count");
}

#[test]
fn import_round_trips() {
    round_trip(
        shared_install(),
        "BEL",
        Date(1936, 1, 1),
        game("import"),
        &DLC,
    );
}

/// `import_bel_army_is_lossless`: the real BEL army (1936 and 1939),
/// imported, built and read back, equals the game's.
#[test]
#[ignore = "needs the installed game"]
fn import_bel_army_is_lossless() {
    let install = army_common::common::real_install().expect("game installed");
    let game = <march_hoi4::Hoi4Pack as march_gamepack::GamePack>::load_game(
        &march_hoi4::Hoi4Pack::bundled().unwrap(),
        Some(&install),
    )
    .unwrap();
    let dlcs = march_hoi4::army::read::known_dlcs(&install);
    let dlcs: Vec<&str> = dlcs.iter().map(String::as_str).collect();
    for at in [Date(1936, 1, 1), Date(1939, 1, 1)] {
        round_trip(&install, "BEL", at, game.clone(), &dlcs);
    }
}

/// Every country's army (1936 and 1939) round-trips.
#[test]
#[ignore = "needs the installed game"]
fn import_every_country_round_trips() {
    let install = army_common::common::real_install().expect("game installed");
    let game = <march_hoi4::Hoi4Pack as march_gamepack::GamePack>::load_game(
        &march_hoi4::Hoi4Pack::bundled().unwrap(),
        Some(&install),
    )
    .unwrap();
    let dlcs = march_hoi4::army::read::known_dlcs(&install);
    let mut failed = Vec::new();
    let mut count = 0;
    for at in [Date(1936, 1, 1), Date(1939, 1, 1)] {
        for obj in &game.objects["Country"] {
            if import_army_from_install(&install, &obj.id, at).is_none() {
                continue;
            }
            count += 1;
            let (tag, g, install, dlcs) =
                (obj.id.clone(), game.clone(), install.clone(), dlcs.clone());
            let ok = std::panic::catch_unwind(move || {
                let d: Vec<&str> = dlcs.iter().map(String::as_str).collect();
                round_trip(&install, &tag, at, g, &d)
            });
            if ok.is_err() {
                failed.push(format!("{} {at}", obj.id));
            }
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {count} failed: {failed:?}",
        failed.len()
    );
}
