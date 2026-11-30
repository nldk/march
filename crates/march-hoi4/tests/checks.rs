//! The pack's `checks.toml` (rules for `march check`) loads and names the
//! constructs and folders the pack really has.

use march_gamepack::GamePack;
use march_gamepack::checks::FieldIs;
use march_hoi4::Hoi4Pack;

#[test]
fn hoi4_pack_has_check_rules() {
    let pack = Hoi4Pack::bundled().unwrap();
    let rules = pack.check_rules().expect("hoi4 provides check rules");
    let event = rules
        .unreferenced
        .iter()
        .find(|r| r.construct == "event")
        .expect("events must be fired");
    assert!(
        event
            .unless
            .iter()
            .any(|t| t.field == "triggeredOnly" && t.is == FieldIs::False)
    );
    assert!(
        rules
            .ids
            .iter()
            .any(|r| r.dir == "events" && r.kind == "event")
    );
    assert!(rules.prerequisites.iter().any(|r| r.construct == "focus"));
    assert_eq!(rules.flag_kinds, ["Flag"]);
    assert_eq!(rules.loc_dir.as_deref(), Some("localisation"));
    assert!(rules.ignore_files.iter().any(|f| f == "descriptor.mod"));
    assert_eq!(rules.error_log.as_deref(), Some("logs/error.log"));
}
