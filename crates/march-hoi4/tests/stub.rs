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

#[test]
fn hoi4_surfaces() {
    use march_gamepack::OutputKind;
    use march_pdx::PdxOp;
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    assert_eq!(pack.compare_ops(), &[PdxOp::Lt, PdxOp::Gt, PdxOp::Eq]);
    assert_eq!(pack.variables().set, "set_variable");
    assert_eq!(pack.variables().check, "check_variable");
    assert_eq!(
        pack.output_path(
            &OutputKind::Localisation {
                language: "english".into()
            },
            "m"
        ),
        "localisation/english/m_l_english.yml"
    );
    assert_eq!(
        pack.output_path(&OutputKind::ScriptedEffects, "m"),
        "common/scripted_effects/m_effects.txt"
    );

    let degraded = pack.load_game(None).unwrap();
    assert_eq!(degraded.version, None);
    assert!(degraded.objects.is_empty());

    let dir = std::env::temp_dir().join(format!("march-hoi4-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("launcher-settings.json"),
        r#"{ "rawVersion": "1.20.0.0", "version": "x" }"#,
    )
    .unwrap();
    let game = pack.load_game(Some(&dir)).unwrap();
    assert_eq!(game.version.as_deref(), Some("1.20.0.0"));
    std::fs::remove_dir_all(&dir).unwrap();
}
