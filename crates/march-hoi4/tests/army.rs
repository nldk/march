//! `army { … }` → the game's order-of-battle files (shapes of the 1.20
//! `history/units/BEL_WW_1936_lar_ncns.txt` and `BEL_1936_air_bba.txt`).

mod army_common;

use army_common::{compile, game};

const ARMY: &str = r#"setup BEL { army {
    template Infanterie {
        name = "Division d'Infanterie"
        regiments = [[infantry, infantry], [infantry], [artillery_brigade]]
        support = [engineer, recon]
        namesGroup = BEL_INF_01
        paradox { priority = 2 }
    }
    template Grenzer {
        regiments = [[bicycle_battalion]]
    }
    division "1e Infanterie" { template = Infanterie; at = Province(6446); experience = 10%; equipment = 80% }
    division { template = Infanterie; at = Province(516); nameOrder = 5 }
    division {
        template = Grenzer
        at = Province(516)
        manpower = 50%
        paradox { force_equipment_variants = { infantry_equipment_1 = { owner = "BEL" } } }
    }
    production { equipment = infantry_equipment_1; factories = 2; progress = 52%; efficiency = 100; manufacturer = BEL_fn_herstal_organization }
    paradox { create_colonial_division_template = { subject = COG } }
} }
"#;

#[test]
fn land_oob_file_shape() {
    let out = compile(ARMY, game("army-land"), &[]);
    out.assert_clean();
    assert_eq!(
        out.file("history/units/m_BEL.txt"),
        "division_template = {\n\
         \tname = \"Division d'Infanterie\"\n\
         \tdivision_names_group = BEL_INF_01\n\
         \tregiments = {\n\
         \t\tinfantry = {\n\t\t\tx = 0\n\t\t\ty = 0\n\t\t}\n\
         \t\tinfantry = {\n\t\t\tx = 0\n\t\t\ty = 1\n\t\t}\n\
         \t\tinfantry = {\n\t\t\tx = 1\n\t\t\ty = 0\n\t\t}\n\
         \t\tartillery_brigade = {\n\t\t\tx = 2\n\t\t\ty = 0\n\t\t}\n\
         \t}\n\
         \tsupport = {\n\
         \t\tengineer = {\n\t\t\tx = 0\n\t\t\ty = 0\n\t\t}\n\
         \t\trecon = {\n\t\t\tx = 0\n\t\t\ty = 1\n\t\t}\n\
         \t}\n\
         \tpriority = 2\n\
         }\n\
         division_template = {\n\
         \tname = \"Grenzer\"\n\
         \tregiments = {\n\
         \t\tbicycle_battalion = {\n\t\t\tx = 0\n\t\t\ty = 0\n\t\t}\n\
         \t}\n\
         }\n\
         create_colonial_division_template = { subject = COG }\n\
         units = {\n\
         \tdivision = {\n\
         \t\tname = \"1e Infanterie\"\n\
         \t\tlocation = 6446\n\
         \t\tdivision_template = \"Division d'Infanterie\"\n\
         \t\tstart_experience_factor = 0.1\n\
         \t\tstart_equipment_factor = 0.8\n\
         \t}\n\
         \tdivision = {\n\
         \t\tdivision_name = {\n\t\t\tis_name_ordered = yes\n\t\t\tname_order = 5\n\t\t}\n\
         \t\tlocation = 516\n\
         \t\tdivision_template = \"Division d'Infanterie\"\n\
         \t}\n\
         \tdivision = {\n\
         \t\tlocation = 516\n\
         \t\tdivision_template = \"Grenzer\"\n\
         \t\tstart_manpower_factor = 0.5\n\
         \t\tforce_equipment_variants = { infantry_equipment_1 = { owner = \"BEL\" } }\n\
         \t}\n\
         }\n\
         instant_effect = {\n\
         \tadd_equipment_production = {\n\
         \t\tequipment = {\n\t\t\ttype = infantry_equipment_1\n\t\t\tcreator = \"BEL\"\n\t\t}\n\
         \t\trequested_factories = 2\n\
         \t\tprogress = 0.52\n\
         \t\tefficiency = 100\n\
         \t\tindustrial_manufacturer = mio:BEL_fn_herstal_organization\n\
         \t}\n\
         }\n"
    );
    assert!(
        !out.files.keys().any(|p| p.contains("_air")),
        "no air wings, no air file: {:?}",
        out.files.keys()
    );
    assert!(
        !out.files.keys().any(|p| p.starts_with("localisation/")),
        "names are not localised: {:?}",
        out.files.keys()
    );
}

#[test]
fn air_oob_file_shape() {
    let src = r#"setup BEL { army {
    airWing {
        at = State(6)
        equipment = small_plane_airframe_0
        amount = 43
        creator = ENG
        design = "Hawker Fury"
        name = "2e Regiment"
        ace { paradox { name = "Jean" surname = "Offenberg" } }
    }
    airWing { at = State(6); equipment = small_plane_airframe_0; amount = 5 }
    airWing { at = State(7); equipment = fighter_equipment_0; amount = 12 }
    airWing { at = State(6); equipment = small_plane_airframe_0; amount = 2 }
} }
"#;
    let out = compile(src, game("army-air"), &["By Blood Alone"]);
    out.assert_clean();
    assert_eq!(
        out.file("history/units/m_BEL_air.txt"),
        "air_wings = {\n\
         \t6 = {\n\
         \t\tsmall_plane_airframe_0 = {\n\
         \t\t\towner = \"BEL\"\n\t\t\tamount = 43\n\t\t\tcreator = \"ENG\"\n\t\t\tversion_name = \"Hawker Fury\"\n\
         \t\t}\n\
         \t\tname = \"2e Regiment\"\n\
         \t\tace = {\n\t\t\tname = \"Jean\" surname = \"Offenberg\"\n\t\t}\n\
         \t\tsmall_plane_airframe_0 = {\n\t\t\towner = \"BEL\"\n\t\t\tamount = 5\n\t\t}\n\
         \t}\n\
         \t7 = {\n\
         \t\tfighter_equipment_0 = {\n\t\t\towner = \"BEL\"\n\t\t\tamount = 12\n\t\t}\n\
         \t}\n\
         \t6 = {\n\
         \t\tsmall_plane_airframe_0 = {\n\t\t\towner = \"BEL\"\n\t\t\tamount = 2\n\t\t}\n\
         \t}\n\
         }\n",
        "wings keep their order; a state comes back as a new block"
    );
    assert!(!out.files.contains_key("history/units/m_BEL.txt"));
}

fn errors(src: &str, requires: &[&str]) -> Vec<(String, String)> {
    let out = compile(src, game("army-errors"), requires);
    out.diagnostics
        .iter()
        .filter(|d| d.severity == march_diagnostics::Severity::Error)
        .map(|d| (d.code.to_string(), d.message.clone()))
        .collect()
}

#[test]
fn template_over_5x5_is_an_error() {
    let six = "infantry, infantry, infantry, infantry, infantry, infantry";
    let five = "infantry, infantry, infantry, infantry, infantry";
    for (regiments, support, what) in [
        (
            format!("[[{five}], [{five}], [{five}], [{five}], [{five}], [infantry]]"),
            "[]",
            "6 columns",
        ),
        (format!("[[{six}]]"), "[]", "6 regiments"),
        (
            format!("[[{five}]]"),
            "[engineer, recon, engineer, recon, engineer, recon]",
            "6 support",
        ),
    ] {
        let src = format!(
            "setup BEL {{ army {{\n    template T {{ regiments = {regiments}; support = {support} }}\n}} }}\n"
        );
        let errs = errors(&src, &[]);
        assert!(
            errs.iter().any(|(c, m)| c == "E1340" && m.contains(what)),
            "{what}: {errs:?}"
        );
    }
    let ok = format!(
        "setup BEL {{ army {{\n    template T {{ regiments = [[{five}], [{five}], [{five}], [{five}], [{five}]]; support = [engineer, recon, engineer, recon, engineer] }}\n}} }}\n"
    );
    assert_eq!(errors(&ok, &[]), []);
}

#[test]
fn unknown_template_is_an_error() {
    let errs = errors(
        "setup BEL { army {\n    template A { regiments = [[infantry]] }\n    division { template = B; at = Province(516) }\n} }\n",
        &[],
    );
    assert!(
        errs.iter().any(|(c, m)| c == "E1341" && m.contains("`B`")),
        "{errs:?}"
    );
    let errs = errors(
        "setup BEL { army {\n    template A { regiments = [[infantry]] }\n    template A { regiments = [[infantry]] }\n} }\n",
        &[],
    );
    assert!(errs.iter().any(|(c, _)| c == "E1341"), "{errs:?}");
}

#[test]
fn division_at_must_be_land_province() {
    let errs = errors(
        "setup BEL { army {\n    template A { regiments = [[infantry]] }\n    division { template = A; at = Province(9000) }\n} }\n",
        &[],
    );
    assert!(errs.iter().any(|(c, _)| c == "E0201"), "{errs:?}");
}

#[test]
fn unknown_sub_unit_is_an_error() {
    let errs = errors(
        "setup BEL { army {\n    template A { regiments = [[infantry, fighter]] }\n} }\n",
        &[],
    );
    assert!(
        errs.iter()
            .any(|(c, m)| c == "E0201" && m.contains("fighter")),
        "{errs:?}"
    );
}

#[test]
fn statement_in_army_is_an_error() {
    let errs = errors(
        "setup BEL { army {\n    template A { regiments = [[infantry]] }\n    addPoliticalPower(10)\n} }\n",
        &[],
    );
    assert!(errs.iter().any(|(c, _)| c == "E1344"), "{errs:?}");
}

#[test]
fn dlc_only_unit_needs_requires_dlc() {
    let src = "setup BEL { army {\n    template Cavalerie { regiments = [[armored_car]] }\n} }\n";
    let errs = errors(src, &[]);
    assert!(
        errs.iter()
            .any(|(c, m)| c == "E1342" && m.contains("armored_car") && m.contains("La Resistance")),
        "{errs:?}"
    );
    assert_eq!(errors(src, &["La Resistance"]), []);
    // A sub-unit one ungated technology also enables needs no DLC.
    assert_eq!(
        errors(
            "setup BEL { army {\n    template T { regiments = [[infantry]]; support = [recon] }\n} }\n",
            &[]
        ),
        []
    );
}

#[test]
fn dlc_only_equipment_in_air_wing_and_production() {
    let src = "setup BEL { army {\n    airWing { at = State(6); equipment = small_plane_airframe_0; amount = 5 }\n    \
               production { equipment = light_tank_chassis_1 }\n} }\n";
    let errs = errors(src, &[]);
    assert!(
        errs.iter()
            .any(|(c, m)| c == "E1342" && m.contains("By Blood Alone")),
        "{errs:?}"
    );
    assert!(
        errs.iter()
            .any(|(c, m)| c == "E1342" && m.contains("No Step Back")),
        "{errs:?}"
    );
    assert_eq!(errors(src, &["By Blood Alone", "No Step Back"]), []);
}

#[test]
fn no_game_data_warns() {
    let out = compile(
        "setup BEL { army {\n    template T { regiments = [[infantry]] }\n} }\n",
        march_gamepack::GameData::default(),
        &[],
    );
    out.assert_clean();
    assert!(out.codes().contains(&"W1340"), "{:?}", out.codes());
}

/// Every set_oob / oob / set_air_oob node anywhere in `nodes`.
fn oob_nodes(nodes: &[march_pdx::PdxNode]) -> Vec<String> {
    let mut out = Vec::new();
    for n in nodes {
        if march_hoi4::army::OOB_KEYS.contains(&n.key.as_str()) {
            out.push(
                march_pdx::write_script(std::slice::from_ref(n))
                    .trim()
                    .to_string(),
            );
        }
        if let march_pdx::PdxValue::Block(b) = &n.value {
            out.extend(oob_nodes(b));
        }
    }
    out
}

#[test]
fn granted_dlc_allows_dlc_units() {
    let out = compile(
        "setup BEL {\n    withDlc \"La Resistance\" {\n        army { template Cavalerie { regiments = [[armored_car]] } }\n    }\n}\n",
        game("army-granted"),
        &[],
    );
    out.assert_clean();
    assert!(
        out.files
            .contains_key("history/units/m_BEL_la_resistance.txt"),
        "{:?}",
        out.files.keys()
    );
    let steps: Vec<String> = out.patches[0]
        .steps
        .iter()
        .map(|s| format!("{:?}", s.op))
        .collect();
    assert_eq!(steps.len(), 1, "{steps:?}");
    assert!(steps[0].contains("has_dlc") && steps[0].contains("m_BEL_la_resistance"));
}

/// The effective land and air OOB of a player: the last registration of
/// each in what they get up to `at`.
fn effective(nodes: &[march_pdx::PdxNode], at: &str, dlc: &[&str]) -> (String, String) {
    use march_gamepack::start::DlcSet;
    let owned: Vec<String> = dlc.iter().map(|s| s.to_string()).collect();
    let seen = march_pdx::patch::view(
        nodes,
        at,
        &march_hoi4::army::DlcCond::new(DlcSet::all(&owned)),
    );
    let last = |keys: &[&str]| {
        seen.iter()
            .rev()
            .find(|n| keys.contains(&n.key.as_str()))
            .and_then(|n| match &n.value {
                march_pdx::PdxValue::Str(s) | march_pdx::PdxValue::Ident(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default()
    };
    (last(&["set_oob", "oob"]), last(&["set_air_oob"]))
}

const ALL_DLC: [&str; 4] = [
    "Gotterdammerung",
    "La Resistance",
    "By Blood Alone",
    "Man the Guns",
];

fn patched_history(out: &army_common::Build) -> Vec<march_pdx::PdxNode> {
    assert_eq!(out.patches.len(), 1, "{:?}", out.patches);
    assert_eq!(
        out.patches[0].target,
        march_ir::ir::PatchTarget::Country("BEL".into())
    );
    let text = army_common::apply_patch(
        &format!("oob = \"BEL_OLD\"\n{}", army_common::BEL_HISTORY),
        &out.patches[0],
    );
    march_pdx::reader::read_script(&text, march_diagnostics::FileId(0)).0
}

#[test]
fn army_output_replaces_every_oob_branch() {
    let out = compile(
        "setup BEL { army {\n    template T { regiments = [[infantry]] }\n    \
         airWing { at = State(6); equipment = fighter_equipment_0; amount = 5 }\n} }\n",
        game("army-country"),
        &[],
    );
    out.assert_clean();
    let nodes = patched_history(&out);
    assert_eq!(
        oob_nodes(&nodes),
        ["set_oob = \"m_BEL\"", "set_air_oob = \"m_BEL_air\""],
        "no game registration is left in any branch or bookmark"
    );
    let text = march_pdx::write_script(&nodes);
    for kept in [
        "set_naval_oob = \"BEL_1936_naval_mtg\"",
        "set_naval_oob = \"BEL_1936_naval_legacy\"",
        "ruling_party = democratic",
    ] {
        assert!(text.contains(kept), "{text}");
    }
    let mine = ("m_BEL".to_string(), "m_BEL_air".to_string());
    for at in ["1936.1.1", "1939.1.1"] {
        assert_eq!(effective(&nodes, at, &ALL_DLC), mine, "every DLC, {at}");
        assert_eq!(effective(&nodes, at, &[]), mine, "no DLC, {at}");
    }
}

#[test]
fn army_keeps_the_part_it_lacks() {
    let out = compile(
        "setup BEL { army { template T { regiments = [[infantry]] } } }\n",
        game("army-country"),
        &[],
    );
    out.assert_clean();
    let nodes = patched_history(&out);
    assert_eq!(
        effective(&nodes, "1936.1.1", &ALL_DLC),
        ("m_BEL".into(), "BEL_1936_air_bba".into())
    );
    assert_eq!(
        effective(&nodes, "1936.1.1", &[]),
        ("m_BEL".into(), "BEL_1936_air_legacy".into())
    );
}

#[test]
fn per_bookmark_and_dlc_armies() {
    let src = r#"setup BEL {
    army { template T { regiments = [[infantry]] } }
    withDlc "By Blood Alone" {
        army { airWing { at = State(6); equipment = small_plane_airframe_0; amount = 24 } }
    }
    withoutDlc "By Blood Alone" {
        army { airWing { at = State(6); equipment = fighter_equipment_0; amount = 24 } }
    }
    at 1939.1.1 {
        army { template T39 { regiments = [[infantry, infantry]] } }
    }
}
"#;
    let out = compile(src, game("army-country"), &[]);
    out.assert_clean();
    for path in [
        "history/units/m_BEL.txt",
        "history/units/m_BEL_by_blood_alone_air.txt",
        "history/units/m_BEL_no_by_blood_alone_air.txt",
        "history/units/m_BEL_1939.txt",
    ] {
        assert!(
            out.files.contains_key(path),
            "{path}: {:?}",
            out.files.keys()
        );
    }
    let nodes = patched_history(&out);
    let bba = || "m_BEL_by_blood_alone_air".to_string();
    let legacy = || "m_BEL_no_by_blood_alone_air".to_string();
    assert_eq!(
        effective(&nodes, "1936.1.1", &ALL_DLC),
        ("m_BEL".into(), bba())
    );
    assert_eq!(
        effective(&nodes, "1936.1.1", &[]),
        ("m_BEL".into(), legacy())
    );
    assert_eq!(
        effective(&nodes, "1939.1.1", &ALL_DLC),
        ("m_BEL_1939".into(), bba())
    );
    assert_eq!(
        effective(&nodes, "1939.1.1", &[]),
        ("m_BEL_1939".into(), legacy())
    );
}

#[test]
fn two_armies_for_the_same_players_is_an_error() {
    let errs = errors(
        "setup BEL {\n    withDlc \"La Resistance\" { army { template A { regiments = [[infantry]] } } }\n    \
         withDlc \"La Resistance\" { army { template B { regiments = [[infantry]] } } }\n}\n",
        &[],
    );
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "E1343");
}
