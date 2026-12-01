//! Generated script for checker fixes, through the `march` binary (degraded
//! mode: `MARCH_GAME_DIR` is not a game install).

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const MOD_TOML: &str = "[mod]\nname = \"M\"\nid = \"m\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n\n[mods]\nkaiserreich = { workshop = 1521695605 }\n";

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

/// Generated-layer fixture (hand-written, not game files): untyped calls.
const EFFECTS_DOC: &str = "# Effects

## add_timed_thing

* Supported Scopes: COUNTRY
* Supported Targets: none

```
Adds an idea for some days.
```

## do_thing

* Supported Scopes: COUNTRY
* Supported Targets: none
";

const TRIGGERS_DOC: &str = "# Triggers

## has_thing

* Supported Scopes: COUNTRY
* Supported Targets: none
";

/// Builds `src` as `src/main.march`; returns (success, stderr, events file).
fn build(src: &str) -> (bool, String, String) {
    build_in(src, false)
}

/// With `install`: a fake game install whose documentation is synced
/// first (`march pack sync`), so the generated layer is loaded.
fn build_in(src: &str, install: bool) -> (bool, String, String) {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(tmp.path().join("mod.toml"), MOD_TOML).unwrap();
    fs::write(tmp.path().join("src/main.march"), src).unwrap();
    if install {
        let game = tmp.path().join("game");
        fs::create_dir_all(game.join("documentation")).unwrap();
        fs::write(
            game.join("launcher-settings.json"),
            r#"{ "rawVersion": "1.20.0" }"#,
        )
        .unwrap();
        fs::write(
            game.join("documentation/effects_documentation.md"),
            EFFECTS_DOC,
        )
        .unwrap();
        fs::write(
            game.join("documentation/triggers_documentation.md"),
            TRIGGERS_DOC,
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

/// Builds and expects success; the events file with whitespace collapsed.
fn script(src: &str) -> String {
    let (ok, err, events) = build(src);
    assert!(ok, "{err}");
    flat(&events)
}

fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has(script: &str, want: &str) {
    assert!(
        script.contains(&flat(want)),
        "missing `{want}` in:\n{script}"
    );
}

fn fails_with(src: &str, code: &str) -> String {
    let (ok, err, _) = build(src);
    assert!(!ok, "expected {code}:\n{err}");
    assert!(
        err.contains(&format!("error[{code}]")),
        "expected {code}:\n{err}"
    );
    err
}

#[test]
fn scope_equality_script() {
    let s = script(
        r#"event E for Country {
    title = "E"
    when (this == BEL)
    option "ok" {
        if (this != BEL) { politicalPower += 1 }
        if (capital.owner == BEL) { politicalPower += 2 }
        if (capital == State(6)) { politicalPower += 3 }
        for (s in ownedStates where (s.owner == BEL)) { s.infrastructure += 1 }
        if (root == from) { politicalPower += 5 }
        if (BEL == BEL) { politicalPower += 6 }
    }
}
event S for State {
    title = "S"
    when (owner == BEL && controller != owner)
    option "ok" { owner.politicalPower += 1 }
}
"#,
    );
    has(&s, "trigger = { tag = BEL }");
    has(
        &s,
        "if = { limit = { NOT = { tag = BEL } } add_political_power = 1 }",
    );
    has(
        &s,
        "if = { limit = { capital_scope = { is_owned_by = BEL } } add_political_power = 2 }",
    );
    has(
        &s,
        "if = { limit = { capital_scope = { state = 6 } } add_political_power = 3 }",
    );
    has(&s, "every_owned_state = { limit = { is_owned_by = BEL }");
    has(
        &s,
        "if = { limit = { ROOT = { tag = FROM } } add_political_power = 5 }",
    );
    has(&s, "add_political_power = 6");
    has(
        &s,
        "trigger = { is_owned_by = BEL NOT = { is_controlled_by = OWNER } }",
    );
    assert!(!s.contains("always = no"), "{s}");
}

#[test]
fn scope_equality_without_a_trigger_is_e0305() {
    fails_with(
        r#"event E for Character {
    title = "E"
    when (this == root)
    option "ok" { }
}
"#,
        "E0305",
    );
}

const FIRE: &str = r#"extern event KrCountry = "kr.1"
extern event KrState = "kr.2": State

event Start for Country {
    title = "Start"
    option "ok" {
        fire(News)
        fire(Plain, delay: 1 day)
        fire(KrCountry)
        capital.fire(St, delay: 2 days)
        for (s in ownedStates) { s.fire(KrState) }
    }
}
event News for Country {
    title = "News"
    news = true
    option "ok" { }
}
event Plain for Country {
    title = "Plain"
    option "ok" { }
}
event St for State {
    title = "St"
    option "ok" { }
}
"#;

#[test]
fn fire_picks_the_event_kind() {
    let s = script(FIRE);
    has(&s, "news_event = { id = m.2 }");
    has(&s, "country_event = { id = m.3 days = 1 }");
    has(&s, "country_event = { id = kr.1 }");
    has(
        &s,
        "capital_scope = { state_event = { id = m.4 days = 2 } }",
    );
    has(&s, "every_owned_state = { state_event = { id = kr.2 } }");
}

#[test]
fn firing_a_state_event_on_a_country_is_e0301() {
    let err = fails_with(
        &FIRE.replace("capital.fire(St, delay: 2 days)", "fire(St)"),
        "E0301",
    );
    assert!(err.contains("state_event"), "{err}");
}

/// Vanilla `events/USA.txt`: `state_event = { id = usa.61 trigger_for =
/// controller }`; the values are the 1.20 `state_event` documentation's.
#[test]
fn state_events_take_trigger_for() {
    let s = script(&FIRE.replace(
        "capital.fire(St, delay: 2 days)",
        "capital.fire(St, triggerFor: Controller)\n        capital.fire(St, delay: 2 days, triggerFor: Root)",
    ));
    has(
        &s,
        "capital_scope = { state_event = { id = m.4 trigger_for = controller } }",
    );
    has(
        &s,
        "capital_scope = { state_event = { id = m.4 days = 2 trigger_for = root } }",
    );
    // Only state events have it.
    fails_with(
        &FIRE.replace(
            "fire(Plain, delay: 1 day)",
            "fire(Plain, triggerFor: Owner)",
        ),
        "E0307",
    );
}

const EXTERN_NEWS: &str = r#"extern event KrNews = "kr.5": news

event Start for Country {
    title = "Start"
    option "ok" {
        fire(KrNews, delay: 1 day)
    }
}
"#;

#[test]
fn extern_news_events_fire_as_news() {
    let s = script(EXTERN_NEWS);
    has(&s, "news_event = { id = kr.5 days = 1 }");
    // News events are country events.
    let err = fails_with(
        &EXTERN_NEWS.replace("fire(KrNews, delay: 1 day)", "capital.fire(KrNews)"),
        "E0301",
    );
    assert!(err.contains("news_event"), "{err}");
    // Neither a scope type nor a Bool field of `event`.
    let err = fails_with(&EXTERN_NEWS.replace(": news", ": newsy"), "E0201");
    assert!(err.contains("newsy"), "{err}");
}

const RAW_CALLS: &str = r#"extern idea Neutral
event E for Country {
    title = "E"
    option "ok" {
        addTimedThing(idea: GER_character_token_air_chief, days: 30)
        addTimedThing(idea: Neutral, days: 2 * 5)
        addTimedThing(paradox { idea = x days = 30 })
        doThing(true)
        doThing()
        if (hasThing(yes)) { politicalPower += 1 }
    }
}
"#;

#[test]
fn untyped_game_calls_take_named_positional_and_raw_arguments() {
    let (ok, err, events) = build_in(RAW_CALLS, true);
    assert!(ok, "{err}");
    let s = flat(&events);
    has(
        &s,
        "add_timed_thing = { idea = GER_character_token_air_chief days = 30 }",
    );
    has(&s, "add_timed_thing = { idea = Neutral days = 10 }");
    has(&s, "add_timed_thing = { idea = x days = 30 }");
    has(&s, "do_thing = yes");
    has(
        &s,
        "if = { limit = { has_thing = yes } add_political_power = 1 }",
    );
}

#[test]
fn bad_untyped_call_has_one_consistent_error() {
    let src = RAW_CALLS.replace(
        "doThing(true)",
        "doThing(true, idea: x)\n        addTimedThinga(idea: x)",
    );
    let (ok, err, _) = build_in(&src, true);
    assert!(!ok, "{err}");
    assert!(err.contains("error[E0307]"), "{err}");
    assert!(err.contains("unknown function `addTimedThinga`"), "{err}");
    assert!(!err.contains("has no parameter"), "{err}");
    assert_eq!(err.matches("error[").count(), 2, "{err}");
}

/// HOI4 never writes `has_stability = x` (it does not mean "equal"):
/// `==`/`!=` on numeric properties become two strict comparisons.
#[test]
fn numeric_property_equality_uses_strict_comparisons() {
    let s = script(
        r#"event E for Country {
    title = "E"
    option "ok" {
        if (stability == 30%) { politicalPower += 1 }
        if (politicalPower != 50) { politicalPower += 2 }
        if (capital.owner.factories == 10) { politicalPower += 3 }
    }
}
"#,
    );
    has(
        &s,
        "limit = { NOT = { has_stability < 0.3 } NOT = { has_stability > 0.3 } } add_political_power = 1",
    );
    has(
        &s,
        "limit = { OR = { has_political_power < 50 has_political_power > 50 } } add_political_power = 2",
    );
    has(
        &s,
        "limit = { capital_scope = { owner = { NOT = { num_of_factories < 10 } NOT = { num_of_factories > 10 } } } } add_political_power = 3",
    );
    assert!(!s.contains("has_stability = 0.3"), "{s}");
}
