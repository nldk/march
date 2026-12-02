//! Reading an army from a setup's text, and writing one back.

use march_edit::DeclPath;
use march_gamepack::start::{
    AirWingStart, ArmyStart, DivisionStart, ProductionStart, TemplateStart,
};
use march_studio_army::model::{ArmyModel, ReadError};
use march_studio_army::syntax;
use std::path::PathBuf;

pub const SETUP: &str = r#"// Belgium's start
setup BEL {
    stability = 65%
    army {
        template Infanterie {
            regiments = [[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade]]
            support = [engineer, recon]
            namesGroup = BEL_INF_01
        }
        template ChasseursArdennais {
            name = "Chasseurs Ardennais"
            regiments = [[infantry, infantry], [infantry, infantry]]
        }
        division "1e Infanterie" { template = Infanterie; at = Province(6446); experience = 10%; equipment = 80% }
        division { template = ChasseursArdennais; at = Province(3220); nameOrder = 2 }
        airWing { at = State(6); equipment = fighter_equipment_1; amount = 24 }
        production { equipment = infantry_equipment_1; factories = 3 }
        paradox {
            create_colonial_division_template = { name = "x" }
        }
    }
}

setup HOL {
    stability = 50%
}
"#;

fn path(tag: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from("src/setup.march"),
        segments: vec![("setup".into(), tag.into())],
    }
}

#[test]
fn reads_the_army_with_spans() {
    let m = ArmyModel::read(SETUP, &path("BEL")).unwrap();
    assert_eq!(m.setup.name, "BEL");
    assert_eq!(&SETUP[m.setup.close..m.setup.close + 1], "}");
    let a = m.army.expect("an army");
    assert_eq!(a.indent, "        ");
    let t = &a.data.templates;
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].name, "Infanterie");
    assert_eq!(t[0].regiments.len(), 3);
    assert_eq!(t[0].regiments[2], vec!["artillery_brigade".to_owned()]);
    assert_eq!(
        t[0].support,
        vec!["engineer".to_owned(), "recon".to_owned()]
    );
    assert_eq!(t[0].names_group.as_deref(), Some("BEL_INF_01"));
    assert_eq!(t[1].name, "ChasseursArdennais", "the key");
    assert_eq!(
        a.game_name(1),
        "Chasseurs Ardennais",
        "the name in the game"
    );
    assert_eq!(a.game_name(0), "Infanterie", "no name: the key");
    let d = &a.data.divisions;
    assert_eq!(d[0].name.as_deref(), Some("1e Infanterie"));
    assert_eq!(d[0].template, "Infanterie");
    assert_eq!(d[0].province, 6446);
    assert_eq!(d[0].experience, Some(0.1));
    assert_eq!(d[0].equipment, Some(0.8));
    assert_eq!(d[1].name, None, "next from the name list");
    assert_eq!(d[1].name_order, Some(2));
    assert_eq!(d[1].template, "ChasseursArdennais");
    assert_eq!(
        a.data.air_wings,
        vec![AirWingStart {
            state: 6,
            equipment: "fighter_equipment_1".into(),
            amount: 24,
            ..Default::default()
        }]
    );
    assert_eq!(a.data.production[0].factories, 3);
    assert_eq!(a.data.production[0].equipment, "infantry_equipment_1");
    assert_eq!(a.others.len(), 1, "the paradox block is kept");
    assert_eq!(
        a.data.verbatim,
        vec!["create_colonial_division_template = { name = \"x\" }".to_owned()]
    );
    // Spans point at the source.
    let at = a.divisions[0].value("at").unwrap();
    assert_eq!(&SETUP[at], "Province(6446)");
    assert!(a.divisions[0].one_line);
    assert!(!a.templates[0].one_line);
    assert_eq!(&SETUP[a.air_wings[0].value("at").unwrap()], "State(6)");
    assert_eq!(a.by_province().get(&6446), Some(&vec![0]));
    assert_eq!(a.uses("Infanterie"), 1);
}

#[test]
fn setup_without_army_and_missing_setup() {
    let m = ArmyModel::read(SETUP, &path("HOL")).unwrap();
    assert!(m.army.is_none());
    assert_eq!(
        ArmyModel::read(SETUP, &path("FRA")).unwrap_err(),
        ReadError::NotFound
    );
}

#[test]
fn over_full_template_is_read_as_written() {
    let text = "setup BEL {\n    army {\n        template Big {\n            regiments = [[a], [a], [a], [a], [a], [a]]\n        }\n    }\n}\n";
    let m = ArmyModel::read(text, &path("BEL")).unwrap();
    let t = &m.army.unwrap().data.templates[0];
    assert_eq!(t.regiments.len(), 6);
    assert!(!march_studio_army::ops::fits(t));
}

#[test]
fn written_army_reads_back() {
    let army = ArmyStart {
        templates: vec![
            TemplateStart {
                name: "Infanterie".into(),
                regiments: vec![vec!["infantry".into(); 3], vec!["artillery_brigade".into()]],
                support: vec!["engineer".into()],
                names_group: Some("BEL_INF_01".into()),
                verbatim: vec!["priority = 2".into()],
            },
            TemplateStart {
                name: "Chasseurs Ardennais".into(),
                regiments: vec![vec!["infantry".into(); 2]],
                support: vec![],
                names_group: None,
                ..Default::default()
            },
        ],
        divisions: vec![
            DivisionStart {
                name: Some("1e Infanterie".into()),
                template: "Infanterie".into(),
                province: 6446,
                experience: Some(0.1),
                equipment: Some(0.8),
                ..Default::default()
            },
            DivisionStart {
                name: None,
                name_order: Some(3),
                template: "Chasseurs Ardennais".into(),
                province: 3220,
                manpower: Some(0.5),
                ..Default::default()
            },
        ],
        air_wings: vec![AirWingStart {
            state: 6,
            equipment: "Fokker D.XXI".into(),
            amount: 24,
            name: Some("1e Wing".into()),
            design: Some("Fokker D.XXI".into()),
            creator: Some("HOL".into()),
            ace: Some("name = \"Willy\"\nskill = 2".into()),
            verbatim: vec!["start_experience_factor = 0.5".into()],
            ..Default::default()
        }],
        production: vec![ProductionStart {
            equipment: "infantry_equipment_1".into(),
            factories: 3,
            progress: Some(0.5),
            efficiency: Some(100),
            variant: Some("Mauser".into()),
            ..Default::default()
        }],
        verbatim: vec!["set_technology = { infantry_weapons = 1 }".into()],
    };
    let text = format!("setup BEL {{\n{}\n}}\n", syntax::army_text(&army, "    "));
    let m = ArmyModel::read(&text, &path("BEL")).unwrap();
    let b = m.army.unwrap();
    // Read back by key: the game names are kept in `name`.
    let mut expected = army.clone();
    expected.templates[1].name = "ChasseursArdennais".into();
    expected.divisions[1].template = "ChasseursArdennais".into();
    assert_eq!(b.data, expected, "{text}");
    assert_eq!(b.game_name(1), "Chasseurs Ardennais");
    assert!(!text.contains("game."), "bare equipment ids: {text}");
}
