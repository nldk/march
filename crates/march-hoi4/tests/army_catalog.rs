//! The template designer's catalog read from a small hand-written install
//! (same file layout as the game's, made up content).

use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use std::fs;
use std::path::Path;

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn install() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    write(
        r,
        "common/units/foot.txt",
        r#"sub_units = {
	foot = {
		abbreviation = "FOT"
		map_icon_category = infantry
		group = infantry
		combat_width = 2
		max_strength = 25
		max_organisation = 60
		manpower = 1000
		need = { rifle = 100 }
	}
	diggers = {
		abbreviation = "DIG"
		map_icon_category = infantry
		group = support
		combat_width = 0
		max_organisation = 20
		need = { rifle = 10 shovel = 5 }
	}
}
"#,
    );
    write(
        r,
        "common/units/boats.txt",
        "sub_units = {\n\tboat = { map_icon_category = ship need = { hull = 1 } }\n\tplane = { need = { wing = 1 } }\n}\n",
    );
    write(
        r,
        "common/units/equipment/rifles.txt",
        r#"equipments = {
	rifle = {
		year = 1918
		is_archetype = yes
		maximum_speed = 4
		defense = 20
		soft_attack = 3
		build_cost_ic = 0.43
	}
	rifle_0 = { year = 1918 archetype = rifle }
	rifle_1 = {
		year = 1936
		archetype = rifle
		parent = rifle_0
		defense = 22
		soft_attack = 6
		build_cost_ic = 0.5
	}
}
"#,
    );
    write(
        r,
        "common/technologies/guns.txt",
        "technologies = {\n\tbetter_rifles = {\n\t\tenable_equipments = { rifle_1 }\n\t\tpath = { leads_to_tech = x }\n\t}\n\tnothing = { }\n}\n",
    );
    write(
        r,
        "localisation/english/units_l_english.yml",
        "\u{feff}l_english:\n foot:0 \"Foot Soldiers\"\n rifle_1:0 \"Rifle I\"\n",
    );
    dir
}

#[test]
fn catalog_from_install() {
    let dir = install();
    let pack = Hoi4Pack::bundled().unwrap();
    let cat = pack
        .visuals()
        .unwrap()
        .army_catalog(Some(dir.path()))
        .expect("a catalog");
    let ids: Vec<&str> = cat.sub_units.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["diggers", "foot"], "land units only, sorted");
    let foot = cat.sub_unit("foot").unwrap();
    assert_eq!(foot.name, "Foot Soldiers");
    assert_eq!(foot.abbreviation.as_deref(), Some("FOT"));
    assert_eq!(foot.group, "infantry");
    assert!(!foot.support);
    assert_eq!(foot.combat_width, 2.0);
    assert_eq!(foot.max_organisation, 60.0);
    assert_eq!(foot.manpower, 1000.0);
    assert_eq!(foot.need, vec![("rifle".to_owned(), 100.0)]);
    assert_eq!(foot.sprite.as_deref(), Some("GFX_unit_foot_icon_medium"));
    let dig = cat.sub_unit("diggers").unwrap();
    assert!(dig.support);
    assert_eq!(dig.name, "diggers", "no name: the id");
    assert_eq!(dig.need.len(), 2);

    let r1 = cat.equipment("rifle_1").unwrap();
    assert_eq!(r1.name, "Rifle I");
    assert_eq!(r1.archetype.as_deref(), Some("rifle"));
    assert_eq!(r1.year, Some(1936));
    assert_eq!(r1.stat("soft_attack"), 6.0, "own value");
    assert_eq!(r1.stat("maximum_speed"), 4.0, "the archetype's");
    let r0 = cat.equipment("rifle_0").unwrap();
    assert_eq!(r0.stat("defense"), 20.0);
    assert!(cat.equipment("rifle").unwrap().is_archetype);
    assert_eq!(cat.variants("rifle").count(), 2);
    assert_eq!(
        cat.tech_equipment.get("better_rifles"),
        Some(&vec!["rifle_1".to_owned()])
    );
    assert!(!cat.tech_equipment.contains_key("nothing"));
}

#[test]
fn no_install_no_catalog() {
    let pack = Hoi4Pack::bundled().unwrap();
    assert!(pack.visuals().unwrap().army_catalog(None).is_none());
}

#[test]
#[ignore = "reads the installed game"]
fn real_install_catalog() {
    let pack = Hoi4Pack::bundled().unwrap();
    let Some(install) = pack.detect_install() else {
        return;
    };
    let cat = pack
        .visuals()
        .unwrap()
        .army_catalog(Some(&install))
        .unwrap();
    let inf = cat.sub_unit("infantry").expect("infantry");
    assert_eq!(inf.combat_width, 2.0);
    assert_eq!(inf.name, "Infantry");
    assert!(cat.sub_unit("engineer").unwrap().support);
    assert!(
        cat.sub_unit("fighter").is_none(),
        "planes are not land units"
    );
    assert!(
        cat.equipment("infantry_equipment_1")
            .unwrap()
            .stat("soft_attack")
            > 0.0
    );
    eprintln!(
        "{} sub-units, {} equipment, {} techs",
        cat.sub_units.len(),
        cat.equipment.len(),
        cat.tech_equipment.len()
    );
}
