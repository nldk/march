use march_gamepack::{GamePack, Os};

#[test]
fn hoi4_stub() {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    assert_eq!(pack.id(), "hoi4");
    assert!(pack.data().effect("add_political_power").is_some());
    assert!(pack.hook("focus").is_none(), "hooks arrive in track D");
    let linux = pack.default_mod_dir(Os::Linux).unwrap();
    assert!(
        linux.ends_with("Paradox Interactive/Hearts of Iron IV/mod"),
        "{linux:?}"
    );
}
