use march_project::ids::*;

#[test]
fn rename_moves_the_number_to_the_new_key() {
    let mut reg = IdRegistry::load("[ids]\n\"m::Old\" = 3\n\"m::Other\" = 4\n").unwrap();
    assert_eq!(reg.rename("m::Old", "m::New"), Some(3));
    assert_eq!(reg.get("m::New"), Some(3));
    assert_eq!(reg.get("m::Old"), None);
    assert_eq!(reg.assign("m::Next"), 5, "next is unchanged");
    assert_eq!(reg.rename("m::Missing", "m::X"), None);
}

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

#[test]
fn pinning_down_never_frees_the_highest_number() {
    let mut reg = IdRegistry::load("[ids]\n\"a\" = 1\n\"b\" = 5\n").unwrap();
    reg.pin("b", 2).unwrap();
    // 5 was handed out once; it must never be reused, even after a save/load
    let mut reg = IdRegistry::load(&reg.to_toml()).unwrap();
    assert_eq!(reg.assign("c"), 6);
}

#[test]
fn pin_error_becomes_e0702() {
    use march_diagnostics::{FileId, Span};
    let mut reg = IdRegistry::load("[ids]\n\"a\" = 1\n").unwrap();
    let err = reg.pin("b", 1).unwrap_err();
    let d = err.to_diagnostic(Span::new(FileId(0), 0, 1));
    assert_eq!(d.code, "E0702");
}

#[test]
fn entries_lists_every_key_with_its_id() {
    let reg = IdRegistry::load("[ids]\n\"m::B\" = 2\n\"m::A\" = 1\n").unwrap();
    let entries: Vec<(&str, u32)> = reg.entries().collect();
    assert_eq!(entries, [("m::A", 1), ("m::B", 2)]);
}

fn keys(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn numbered_keeps_order_drops_removed_appends_new() {
    let mut reg = IdRegistry::load("[numbered]\nState = [\"m::A\", \"m::B\", \"m::C\"]\n").unwrap();
    assert_eq!(
        reg.numbered("State", &keys(&["m::C", "m::A", "m::D"])),
        vec![
            ("m::A".to_owned(), 1),
            ("m::C".to_owned(), 2),
            ("m::D".to_owned(), 3)
        ]
    );
    assert_eq!(reg.numbered_keys("State"), ["m::A", "m::C", "m::D"]);
    let text = reg.to_toml();
    assert!(
        text.contains("[numbered]\nState = [\"m::A\", \"m::C\", \"m::D\"]"),
        "{text}"
    );
    assert_eq!(IdRegistry::load(&text).unwrap(), reg);
    // The event counter is untouched by numbered lists.
    assert_eq!(reg.assign("m::Event"), 1);
}

#[test]
fn numbered_renamed_from_keeps_place() {
    let mut reg = IdRegistry::load("[numbered]\nState = [\"m::A\", \"m::B\", \"m::C\"]\n").unwrap();
    assert!(reg.rename_numbered("State", "m::B", "m::Bee"));
    assert!(!reg.rename_numbered("State", "m::Missing", "m::X"));
    assert_eq!(
        reg.numbered("State", &keys(&["m::A", "m::Bee", "m::C"])),
        vec![
            ("m::A".to_owned(), 1),
            ("m::Bee".to_owned(), 2),
            ("m::C".to_owned(), 3)
        ]
    );
}

#[test]
fn numbered_empty_list_leaves_no_section() {
    let mut reg = IdRegistry::load("[numbered]\nState = [\"m::A\"]\n").unwrap();
    assert!(reg.numbered("State", &[]).is_empty());
    assert!(!reg.to_toml().contains("numbered"), "{}", reg.to_toml());
}
