//! Army game data: land sub-units and which DLC unlock sub-units and
//! equipment (fixture install, and the real one when installed).

mod army_common;

use march_gamepack::GameData;

fn dlc(game: &GameData, kind: &str, id: &str) -> Option<String> {
    let obj = game.objects.get(kind)?.iter().find(|o| o.id == id);
    obj.unwrap_or_else(|| panic!("no {kind} {id}"))
        .props
        .get("dlc")
        .cloned()
}

#[test]
fn fixture_dlc_needs() {
    let game = army_common::game("data");
    assert_eq!(dlc(&game, "SubUnit", "infantry"), None);
    assert_eq!(
        dlc(&game, "SubUnit", "armored_car").as_deref(),
        Some("La Resistance")
    );
    assert_eq!(
        dlc(&game, "EquipmentType", "small_plane_airframe_0").as_deref(),
        Some("By Blood Alone")
    );
    assert_eq!(
        game.objects["SubUnit"]
            .iter()
            .find(|o| o.id == "infantry")
            .unwrap()
            .props
            .get("group")
            .map(String::as_str),
        Some("infantry")
    );
}

#[test]
#[ignore = "needs the installed game"]
fn real_install_dlc_needs() {
    use march_gamepack::GamePack;
    let install = army_common::common::real_install().expect("game installed");
    let game = march_hoi4::Hoi4Pack::bundled()
        .unwrap()
        .load_game(Some(&install))
        .unwrap();
    assert_eq!(dlc(&game, "SubUnit", "infantry"), None);
    assert_eq!(dlc(&game, "SubUnit", "bicycle_battalion"), None);
    assert_eq!(
        dlc(&game, "SubUnit", "armored_car").as_deref(),
        Some("La Resistance")
    );
    for airframe in ["small_plane_airframe_0", "small_plane_cas_airframe_0"] {
        assert_eq!(
            dlc(&game, "EquipmentType", airframe).as_deref(),
            Some("By Blood Alone"),
            "{airframe}"
        );
    }
    assert_eq!(dlc(&game, "EquipmentType", "infantry_equipment_1"), None);
}
