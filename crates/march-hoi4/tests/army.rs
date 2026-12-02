//! `army { … }` → the game's order-of-battle files (shapes of the 1.20
//! `history/units/BEL_WW_1936_lar_ncns.txt` and `BEL_1936_air_bba.txt`).

mod army_common;

use army_common::{compile, game};

const ARMY: &str = r#"army for BEL {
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
}
"#;

#[test]
fn land_oob_file_shape() {
    let out = compile(ARMY, game("army-land"), &[]);
    out.assert_clean();
    assert_eq!(
        out.file("history/units/m_BEL_1936.txt"),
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
    let src = r#"army for BEL {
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
}
"#;
    let out = compile(src, game("army-air"), &["By Blood Alone"]);
    out.assert_clean();
    assert_eq!(
        out.file("history/units/m_BEL_1936_air.txt"),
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
    assert!(!out.files.contains_key("history/units/m_BEL_1936.txt"));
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
            "army for BEL {{\n    template T {{ regiments = {regiments}; support = {support} }}\n}}\n"
        );
        let errs = errors(&src, &[]);
        assert!(
            errs.iter().any(|(c, m)| c == "E1340" && m.contains(what)),
            "{what}: {errs:?}"
        );
    }
    let ok = format!(
        "army for BEL {{\n    template T {{ regiments = [[{five}], [{five}], [{five}], [{five}], [{five}]]; support = [engineer, recon, engineer, recon, engineer] }}\n}}\n"
    );
    assert_eq!(errors(&ok, &[]), []);
}

#[test]
fn unknown_template_is_an_error() {
    let errs = errors(
        "army for BEL {\n    template A { regiments = [[infantry]] }\n    division { template = B; at = Province(516) }\n}\n",
        &[],
    );
    assert!(
        errs.iter().any(|(c, m)| c == "E1341" && m.contains("`B`")),
        "{errs:?}"
    );
    let errs = errors(
        "army for BEL {\n    template A { regiments = [[infantry]] }\n    template A { regiments = [[infantry]] }\n}\n",
        &[],
    );
    assert!(errs.iter().any(|(c, _)| c == "E1341"), "{errs:?}");
}

#[test]
fn division_at_must_be_land_province() {
    let errs = errors(
        "army for BEL {\n    template A { regiments = [[infantry]] }\n    division { template = A; at = Province(9000) }\n}\n",
        &[],
    );
    assert!(errs.iter().any(|(c, _)| c == "E0201"), "{errs:?}");
}

#[test]
fn unknown_sub_unit_is_an_error() {
    let errs = errors(
        "army for BEL {\n    template A { regiments = [[infantry, fighter]] }\n}\n",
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
        "army for BEL {\n    template A { regiments = [[infantry]] }\n    addPoliticalPower(10)\n}\n",
        &[],
    );
    assert!(errs.iter().any(|(c, _)| c == "E1344"), "{errs:?}");
}

#[test]
fn dlc_only_unit_needs_requires_dlc() {
    let src = "army for BEL {\n    template Cavalerie { regiments = [[armored_car]] }\n}\n";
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
            "army for BEL {\n    template T { regiments = [[infantry]]; support = [recon] }\n}\n",
            &[]
        ),
        []
    );
}

#[test]
fn dlc_only_equipment_in_air_wing_and_production() {
    let src = "army for BEL {\n    airWing { at = State(6); equipment = small_plane_airframe_0; amount = 5 }\n    \
               production { equipment = light_tank_chassis_1 }\n}\n";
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
fn granted_dlc_allows_dlc_units() {
    use march_hoi4::army::{ArmyCx, lower_army};
    let out = compile(
        "army for BEL {\n    template Cavalerie { regiments = [[armored_car]] }\n}\n",
        game("army-granted"),
        &["La Resistance"],
    );
    out.assert_clean();
    // The library function used by `setup`: a `withDlc "La Resistance"` army.
    let mut decl = march_ir::ir::IrDecl {
        construct: "army".into(),
        generated_id: "m.army1".into(),
        for_target: None,
        for_scope: None,
        fields: Default::default(),
        clauses: Default::default(),
        blocks: Default::default(),
        children: Vec::new(),
        layout: None,
        span: march_diagnostics::Span::new(march_diagnostics::FileId(0), 0, 1),
    };
    let mut t = decl.clone();
    t.construct = "template".into();
    t.generated_id = "m.army1.template1".into();
    t.fields.insert(
        "regiments".into(),
        march_ir::ir::Typed {
            node: march_ir::ir::IrArg::Const(march_pdx::PdxValue::Block(vec![
                march_pdx::PdxNode::bare(march_pdx::PdxValue::Block(vec![
                    march_pdx::PdxNode::bare(march_pdx::PdxValue::Ident("armored_car".into())),
                ])),
            ])),
            ty: march_ir::types::Type::Unit,
            constness: march_ir::types::Constness::Const,
            span: decl.span,
        },
    );
    decl.children.push(t);
    let loc = vec![march_ir::ir::IrLoc {
        key: "m.army1.template1".into(),
        text: "Cavalerie".into(),
        span: decl.span,
    }];
    let build = march_ir::BuildContext {
        requires_dlc: Vec::new(),
        dlc_objects: [(
            "SubUnit:armored_car".to_string(),
            "La Resistance".to_string(),
        )]
        .into(),
        game_data: true,
    };
    let granted = ["La Resistance".to_string()];
    let cx = |granted: &'static [String]| ArmyCx {
        mod_id: "m",
        tag: "BEL",
        date: march_gamepack::start::Date(1936, 1, 1),
        variant: Some("La Resistance".into()),
        granted_dlc: granted,
        build: &build,
    };
    let granted: &'static [String] = Box::leak(Box::new(granted));
    let lowered = lower_army(&decl, &loc, &cx(granted)).unwrap();
    assert_eq!(
        lowered.files[0].path,
        "history/units/m_BEL_1936_la_resistance.txt"
    );
    assert_eq!(
        march_pdx::write_script(&lowered.effects),
        "set_oob = \"m_BEL_1936_la_resistance\"\n"
    );
    assert!(lower_army(&decl, &loc, &cx(&[])).is_err());
}

#[test]
fn no_game_data_warns() {
    let out = compile(
        "army for BEL {\n    template T { regiments = [[infantry]] }\n}\n",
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
fn army_output_replaces_every_oob_branch() {
    use march_gamepack::start::{Date, DlcSet};
    use march_hoi4::army::{DlcCond, army_patch_ops, drop_later_oob_resets};
    use march_pdx::patch::{apply, view};
    let (mut nodes, _) = march_pdx::reader::read_script_verbatim(
        &format!("oob = \"BEL_OLD\"\n{}", army_common::BEL_HISTORY),
        march_diagnostics::FileId(0),
    );
    let effects = march_pdx::reader::read_script(
        "set_oob = \"m_BEL_1936\"\nset_air_oob = \"m_BEL_1936_air\"\n",
        march_diagnostics::FileId(0),
    )
    .0;
    let all = DlcSet::all(&[
        "Gotterdammerung".into(),
        "La Resistance".into(),
        "By Blood Alone".into(),
        "Man the Guns".into(),
    ]);
    apply(
        &mut nodes,
        &army_patch_ops(&effects),
        &DlcCond::new(all.clone()),
    );
    let notes = drop_later_oob_resets(&mut nodes, Date(1936, 1, 1));
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(
        oob_nodes(&nodes),
        [
            "set_oob = \"m_BEL_1936\"",
            "set_air_oob = \"m_BEL_1936_air\""
        ],
        "no game registration is left in any branch or bookmark"
    );
    let text = march_pdx::write_script(&nodes);
    assert!(
        text.contains("set_naval_oob = \"BEL_1936_naval_mtg\""),
        "{text}"
    );
    assert!(
        text.contains("set_naval_oob = \"BEL_1936_naval_legacy\""),
        "{text}"
    );
    assert!(text.contains("ruling_party = democratic"), "{text}");
    for (dlc, at) in [
        (all.clone(), "1936.1.1"),
        (DlcSet::none(), "1936.1.1"),
        (all, "1939.1.1"),
        (DlcSet::none(), "1939.1.1"),
    ] {
        let seen = view(&nodes, at, &DlcCond::new(dlc.clone()));
        assert_eq!(
            oob_nodes(&seen),
            [
                "set_oob = \"m_BEL_1936\"",
                "set_air_oob = \"m_BEL_1936_air\""
            ],
            "{dlc:?} at {at}"
        );
    }
}
