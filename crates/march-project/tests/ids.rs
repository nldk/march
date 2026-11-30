use march_project::ids::*;

#[test]
fn ids_stable() {
    let mut reg =
        IdRegistry::load("[ids]\n\"events/a.march::A\" = 1\n\"events/a.march::B\" = 2\n").unwrap();
    assert_eq!(reg.assign("events/a.march::C"), 3);
    assert_eq!(reg.assign("events/a.march::A"), 1);
    assert!(reg.pin("events/a.march::D", 2).is_err());
    reg.pin("events/a.march::D", 10).unwrap();
    assert_eq!(reg.assign("events/a.march::E"), 11);
    let text = reg.to_toml();
    let again = IdRegistry::load(&text).unwrap();
    assert_eq!(again, reg);
}

#[test]
fn removed_ids_are_not_reused() {
    let mut reg = IdRegistry::load("[ids]\n\"x::Old\" = 7\n").unwrap();
    // "x::Old" is no longer in the source, but its number stays reserved
    assert_eq!(reg.assign("x::New"), 8);
}

#[test]
fn empty_registry_starts_at_one() {
    let mut reg = IdRegistry::default();
    assert_eq!(reg.assign("a"), 1);
}
