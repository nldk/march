//! Compile-time scans over game data at the size of the real game (about
//! 1,000 states, 400 countries). The timing tests are ignored (run them
//! with `cargo test --release -p march-sema --test perf -- --ignored
//! --nocapture`); the result check always runs.
mod support;

use march_gamepack::{GameData, GameObject};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use support::*;

const STATES: usize = 1000;
const COUNTRIES: usize = 400;

fn tag(i: usize) -> String {
    match i {
        0 => "BEL".into(),
        1 => "HOL".into(),
        _ => format!("T{i:02}"),
    }
}

/// `STATES` states owned round-robin by `COUNTRIES` countries (BEL owns
/// states 1, 401, 801), each with an owner, category and manpower.
fn big_game() -> GameData {
    let mut objects = BTreeMap::new();
    let countries = (0..COUNTRIES)
        .map(|i| GameObject {
            id: tag(i),
            name: format!("Country {i}"),
            props: [("file".to_string(), format!("countries/{i}.txt"))].into(),
        })
        .collect();
    objects.insert("Country".to_string(), countries);
    let states = (1..=STATES)
        .map(|i| GameObject {
            id: i.to_string(),
            name: format!("STATE_{i}"),
            props: [
                ("owner".to_string(), tag((i - 1) % COUNTRIES)),
                ("category".to_string(), "town".to_string()),
                ("manpower".to_string(), (1000 + i).to_string()),
            ]
            .into(),
        })
        .collect();
    objects.insert("State".to_string(), states);
    GameData {
        version: Some("1.0".into()),
        objects,
    }
}

const SCAN: &str = "event E for Country BEL {\n    immediate {\n        for (s in states where (s.owner == BEL && s.manpower > 100)) { s.infrastructure += 1 }\n    }\n}\n";
const NO_SCAN: &str =
    "event E for Country BEL {\n    immediate {\n        State(1).infrastructure += 1\n    }\n}\n";

fn check_with(text: &str, game: &GameData) -> (march_sema::CheckOutput, Duration) {
    let mut inp = input(&[("main", text)]);
    inp.game = game.clone();
    let pack = pack();
    let t = Instant::now();
    let out = march_sema::check(&inp, &pack);
    (out, t.elapsed())
}

#[test]
fn scan_over_states_finds_the_owners_states() {
    let game = big_game();
    let (out, _) = check_with(SCAN, &game);
    assert_clean(&out);
    let text = format!("{:?}", decl(&out, "m.1").blocks["immediate"]);
    for id in ["\"1\"", "\"401\"", "\"801\""] {
        assert!(text.contains(&format!("Literal({id})")), "{id}: {text}");
    }
    assert!(!text.contains("Literal(\"2\")"), "{text}");
}

/// Numbers (release build): the scan's share of the check is the
/// difference between checking with and without the loop.
#[test]
#[ignore]
fn scan_over_states_is_fast() {
    let game = big_game();
    let best = |text: &str| (0..5).map(|_| check_with(text, &game).1).min().unwrap();
    let base = best(NO_SCAN);
    let scan = best(SCAN);
    let cost = scan.saturating_sub(base);
    eprintln!(
        "check without scan: {base:?}; with `for (s in states where …)` over {STATES} states: {scan:?}; scan: {cost:?}"
    );
    assert!(cost < Duration::from_millis(20), "scan took {cost:?}");
}
