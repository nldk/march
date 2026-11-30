//! Game values in arithmetic, through the `march` binary: the generated
//! script (snapshot, compared by hand with the game's own idioms), unit
//! errors and E0309. Degraded mode unless a test syncs a fake install whose
//! documentation fixtures are hand-written (never the game's files).

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const MOD_TOML: &str = "[mod]\nname = \"M\"\nid = \"m\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

fn march(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_march"))
        .current_dir(cwd)
        .args(args)
        .env("NO_COLOR", "1")
        .env("MARCH_CACHE_DIR", cwd.join(".cache"))
        .env("MARCH_GAME_DIR", cwd.join("game"))
        .output()
        .expect("run march")
}

/// Hand-written fixtures in the shape of the game's documentation.
const EFFECTS_DOC: &str =
    "# Effects\n\n## do_thing\n\n* Supported Scopes: COUNTRY\n* Supported Targets: none\n";
const TRIGGERS_DOC: &str =
    "# Triggers\n\n## has_thing\n\n* Supported Scopes: COUNTRY\n* Supported Targets: none\n";
const VARIABLES_DOC: &str = "# Dynamic Variables

## Dynamic variables for scope country

### thing_count
* description: number of things

## Dynamic variables for scope global

### tick
* description: current tick
";

/// Builds `src`; with `install`, a fake game install is synced first so the
/// generated layer (with game values) is loaded. Returns (success, stderr,
/// events file).
fn build_in(src: &str, install: bool) -> (bool, String, String) {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(tmp.path().join("mod.toml"), MOD_TOML).unwrap();
    fs::write(tmp.path().join("src/main.march"), src).unwrap();
    if install {
        let doc = tmp.path().join("game/documentation");
        fs::create_dir_all(&doc).unwrap();
        fs::write(
            tmp.path().join("game/launcher-settings.json"),
            r#"{ "rawVersion": "1.20.0" }"#,
        )
        .unwrap();
        fs::write(doc.join("effects_documentation.md"), EFFECTS_DOC).unwrap();
        fs::write(doc.join("triggers_documentation.md"), TRIGGERS_DOC).unwrap();
        fs::write(
            doc.join("dynamic_variables_documentation.md"),
            VARIABLES_DOC,
        )
        .unwrap();
        let out = march(tmp.path(), &["pack", "sync"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let out = march(tmp.path(), &["build"]);
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let events = fs::read_to_string(tmp.path().join("target/default/m/events/m_events.txt"))
        .unwrap_or_default();
    (out.status.success() && !err.contains("error["), err, events)
}

fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn has(script: &str, want: &str) {
    let script = flat(script);
    assert!(
        script.contains(&flat(want)),
        "missing `{want}` in:\n{script}"
    );
}

#[track_caller]
fn fails_with(src: &str, code: &str) -> String {
    let (ok, err, _) = build_in(src, false);
    assert!(!ok, "expected {code}:\n{err}");
    assert!(
        err.contains(&format!("error[{code}]")),
        "expected {code}:\n{err}"
    );
    err
}

const SRC: &str = r#"extend Country {
    var readiness: Percent = 0%
}

effect boost(amount: Percent) {
    warSupport += amount
}

event Values for Country BEL {
    title = "Values"
    when (stability > warSupport && politicalPower > capital.civilianFactories * 10)
    option "Arithmetic" {
        let x = stability * 2
        warSupport += x
        this.readiness += stability / 2
        warSupport += (100% - stability) / 10
        politicalPower += BEL.politicalPower / 10
        boost(stability)
        for (s in ownedStates) {
            prev.readiness += s.civilianFactories * 1%
        }
    }
    option "Conditions" {
        if (!(stability * 2 > 50%) || atWar) {
            politicalPower += armyExperience / 2
        }
        if (capital.civilianFactories >= 2) {
            stability += 1%
        }
    }
}
"#;

#[test]
fn generated_script() {
    let (ok, err, events) = build_in(SRC, false);
    assert!(ok, "{err}");
    insta::assert_snapshot!(events);

    // The game's idioms (checked against vanilla 1.20 script): game values
    // read bare or after a scope keyword in variable effects and
    // `check_variable`; trigger-side temporaries in conditions.
    has(
        &events,
        "trigger = {
             tag = BEL
             check_variable = { stability > has_war_support }
             capital_scope = { set_temp_variable = { m__tmp_1 = industrial_complex_level } }
             multiply_temp_variable = { m__tmp_1 = 10 }
             check_variable = { political_power > var:m__tmp_1 }
         }",
    );
    has(
        &events,
        "set_variable = { global.m__tmp_2 = stability }
         multiply_variable = { global.m__tmp_2 = 2 }
         add_war_support = var:global.m__tmp_2",
    );
    has(
        &events,
        "set_variable = { global.m__tmp_6 = BEL.political_power }",
    );
    has(
        &events,
        "set_variable = { global.m__boost_amount = stability }",
    );
    has(
        &events,
        "every_owned_state = {
             set_variable = { global.m__tmp_7 = industrial_complex_level }
             multiply_variable = { global.m__tmp_7 = 0.01 }
             PREV = { add_to_variable = { m__readiness = var:global.m__tmp_7 } }
         }",
    );
    has(
        &events,
        "capital_scope = { NOT = { check_variable = { industrial_complex_level < 2 } } }",
    );
}

#[test]
fn generated_values_are_readable() {
    let src = "event E for Country BEL {\n    title = \"E\"\n    when (thingCount > tick)\n    option \"o\" {\n        politicalPower += thingCount * 2\n        if (hasThing(stability * 2)) {\n            politicalPower += 1\n        }\n    }\n}\n";
    let (ok, err, events) = build_in(src, true);
    assert!(ok, "{err}");
    // A trigger argument computed in the condition, before the trigger.
    has(
        &events,
        "if = { limit = {
             set_temp_variable = { m__tmp_2 = stability }
             multiply_temp_variable = { m__tmp_2 = 2 }
             has_thing = var:m__tmp_2
         } add_political_power = 1 }",
    );
    has(&events, "check_variable = { thing_count > tick }");
    has(
        &events,
        "set_variable = { global.m__tmp_1 = thing_count }
         multiply_variable = { global.m__tmp_1 = 2 }
         add_political_power = var:global.m__tmp_1",
    );
}

#[test]
fn units_are_checked() {
    let opt = |stmt: &str| {
        format!(
            "event E for Country BEL {{\n    title = \"E\"\n    option \"o\" {{\n        {stmt}\n    }}\n}}\n"
        )
    };
    let err = fails_with(&opt("warSupport += stability + 5"), "E0303");
    assert!(err.contains("did you mean `5%`?"), "{err}");
    fails_with(&opt("warSupport += stability * 5%"), "E0303");
    fails_with(&opt("politicalPower += stability * 2"), "E0303");
    let err = fails_with(&opt("warSupport += (1 - stability) * 10%"), "E0303");
    assert!(err.contains("`100%`"), "{err}");
    // Percent * Int is Percent.
    let (ok, err, _) = build_in(&opt("warSupport += stability * 2"), false);
    assert!(ok, "{err}");
}

#[test]
fn property_without_game_value_is_e0309() {
    let err = fails_with(
        "event E for Country BEL {\n    title = \"E\"\n    option \"o\" {\n        politicalPower += manpower / 1000\n    }\n}\n",
        "E0309",
    );
    assert!(err.contains("`manpower` has no game value"), "{err}");
}
