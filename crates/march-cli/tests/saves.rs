//! Save-compatibility warnings (W1130) and stale `march.ids.toml` entries
//! (W0702) across builds of different kinds, through the `march` binary.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn march(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_march"))
        .current_dir(cwd)
        .args(args)
        .env("NO_COLOR", "1")
        .env("MARCH_CACHE_DIR", cwd.join(".cache"))
        .env("MARCH_GAME_DIR", cwd.join(".no-game"))
        .output()
        .expect("run march")
}

const MOD_TOML: &str = "[mod]\nname = \"M\"\nid = \"m\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n\n[mods]\nkaiserreich = { workshop = 1521695605 }\n\n[variants]\nkr = { with = [\"kaiserreich\"] }\n";

const HELLO: &str = "event Hello for Country BEL {\n    title = \"Hi\"\n    option \"OK\" { politicalPower += 1 }\n}\n";

fn project(src: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(tmp.path().join("mod.toml"), MOD_TOML).unwrap();
    fs::write(tmp.path().join("src/main.march"), src).unwrap();
    tmp
}

/// Builds and returns stderr; the build must succeed.
fn build(dir: &Path, args: &[&str]) -> String {
    let mut all = vec!["build"];
    all.extend_from_slice(args);
    let out = march(dir, &all);
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{err}");
    err
}

#[test]
fn compiler_temporaries_are_not_save_ids() {
    let tmp = project(&format!(
        "effect give(n: Int) {{\n    politicalPower += n\n}}\n\
         event Gift for Country BEL {{\n    title = \"Gift\"\n    option \"OK\" {{\n        var x = 3\n        give(x)\n    }}\n}}\n{HELLO}"
    ));
    build(tmp.path(), &[]);
    let ids = fs::read_to_string(tmp.path().join("target/default/m.ids.json")).unwrap();
    assert!(
        !ids.contains("tmp") && !ids.contains("give_n"),
        "temporaries recorded: {ids}"
    );
    fs::write(tmp.path().join("src/main.march"), HELLO).unwrap();
    let err = build(tmp.path(), &[]);
    // The event itself is gone (W1130 for it), but no temporary is reported.
    assert!(!err.contains("global."), "{err}");
}

#[test]
fn debug_builds_do_not_make_release_builds_warn() {
    let tmp = project(&format!(
        "{HELLO}@debugOnly\n@allow(neverFired)\nevent Dbg for Country BEL {{\n    title = \"Debug\"\n    option \"OK\" {{ politicalPower += 1000 }}\n}}\n"
    ));
    build(tmp.path(), &["--debug"]);
    let err = build(tmp.path(), &[]);
    assert!(!err.contains("W1130") && !err.contains("W0702"), "{err}");
    // And back: the debug build compares with the previous debug build.
    let err = build(tmp.path(), &["--debug"]);
    assert!(!err.contains("W1130") && !err.contains("W0702"), "{err}");
}

#[test]
fn variant_only_ids_are_not_stale_in_other_variants() {
    let tmp = project(&format!(
        "{HELLO}@if(mod(\"kaiserreich\")) {{\n    @allow(neverFired)\n    event Kr for Country BEL {{\n        title = \"Kr\"\n        option \"OK\" {{ politicalPower += 1 }}\n    }}\n}}\n"
    ));
    build(tmp.path(), &["--variant", "kr"]);
    assert!(
        fs::read_to_string(tmp.path().join("march.ids.toml"))
            .unwrap()
            .contains("main::Kr")
    );
    let err = build(tmp.path(), &[]);
    assert!(!err.contains("W0702"), "{err}");
}

#[test]
fn removed_ids_warn_only_after_an_install() {
    let tmp = project(&format!(
        "{HELLO}@allow(neverFired)\nevent Bye for Country BEL {{\n    title = \"Bye\"\n    option \"OK\" {{ politicalPower += 1 }}\n}}\n"
    ));
    build(tmp.path(), &[]);
    fs::write(tmp.path().join("src/main.march"), HELLO).unwrap();
    // Nothing was installed: removing an event while developing is quiet.
    let err = build(tmp.path(), &[]);
    assert!(!err.contains("W1130"), "{err}");

    // Install the build with `Bye`, then remove it again.
    fs::write(
        tmp.path().join("src/main.march"),
        format!(
            "{HELLO}@allow(neverFired)\nevent Bye for Country BEL {{\n    title = \"Bye\"\n    option \"OK\" {{ politicalPower += 1 }}\n}}\n"
        ),
    )
    .unwrap();
    let mods = tmp.path().join("mods");
    fs::create_dir_all(&mods).unwrap();
    let out = march(
        tmp.path(),
        &["install", "--mod-dir", mods.to_str().unwrap()],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        tmp.path()
            .join("target/default/m.installed.ids.json")
            .is_file()
    );
    fs::write(tmp.path().join("src/main.march"), HELLO).unwrap();
    let err = build(tmp.path(), &[]);
    assert!(err.contains("W1130"), "{err}");
}
