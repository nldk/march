//! `where` filters over game objects: what the build's loops keep, what the
//! checker records for tools (`SymbolTable::filters`) and the standalone
//! evaluator (`march_sema::filter`) must all agree.
mod support;

use march_gamepack::{GameData, GameObject};
use march_sema::filter::{GameQuery, filter_objects, matches};
use std::collections::BTreeMap;
use support::*;

const TAGS: [&str; 4] = ["BEL", "HOL", "LUX", "FRA"];

fn obj(id: &str, name: &str, props: &[(&str, String)]) -> GameObject {
    GameObject {
        id: id.into(),
        name: name.into(),
        props: props
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect::<BTreeMap<_, _>>(),
    }
}

/// 40 states (owners round-robin, every third coastal, continent by id),
/// 80 provinces (two per state) and four countries.
fn game() -> GameData {
    let mut objects = BTreeMap::new();
    objects.insert(
        "Country".to_string(),
        TAGS.iter().map(|t| obj(t, t, &[])).collect(),
    );
    let continent = |i: usize| if i <= 30 { "europe" } else { "africa" };
    objects.insert(
        "State".to_string(),
        (1..=40)
            .map(|i| {
                obj(
                    &i.to_string(),
                    &format!("State {i}"),
                    &[
                        ("owner", TAGS[(i - 1) % 4].to_string()),
                        ("coastal", if i % 3 == 0 { "yes" } else { "no" }.into()),
                        ("continent", continent(i).into()),
                        ("manpower", (i * 1000).to_string()),
                        ("category", "town".into()),
                    ],
                )
            })
            .collect(),
    );
    objects.insert(
        "Province".to_string(),
        (1..=80usize)
            .map(|p| {
                let state = p.div_ceil(2);
                obj(
                    &p.to_string(),
                    "",
                    &[
                        ("coastal", if p % 5 == 0 { "yes" } else { "no" }.into()),
                        ("terrain", "plains".into()),
                        ("continent", continent(state).into()),
                        ("state", state.to_string()),
                    ],
                )
            })
            .collect(),
    );
    GameData {
        version: Some("1.0".into()),
        objects,
    }
}

/// The ids a build's loop `for (<var> in <list> where (<cond>))` keeps,
/// read from the effects it generated (`State(n)` / tag literals).
fn loop_keeps(list: &str, var: &str, cond: &str, scope_effect: &str) -> Vec<String> {
    let src = format!(
        "event E for Country BEL {{\n    immediate {{\n        for ({var} in {list} where ({cond})) {{ {var}.{scope_effect} }}\n    }}\n}}\n"
    );
    let mut inp = input(&[("main", &src)]);
    inp.game = game();
    let out = check(&inp);
    assert_clean(&out);
    let text = format!("{:?}", decl(&out, "m.1").blocks["immediate"]);
    text.split("Literal(\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap().to_owned())
        .collect()
}

const STATE_CONDITIONS: &[&str] = &[
    "s.owner == BEL",
    "s.coastal",
    "!s.coastal && s.owner != FRA",
    "s.continent == africa",
    "s.id >= 10 && s.id < 20",
    "s.id > 35 || s.id == 1",
    "[BEL, LUX].contains(s.owner)",
    "[3, 9, 27, 99].contains(s.id)",
    "s.manpower > 25000",
    "s.name == \"State 12\"",
];

#[test]
fn filter_equals_the_builds_loop_over_states() {
    let game = game();
    let pack = pack();
    let q = GameQuery::new(&game, &pack);
    for cond in STATE_CONDITIONS {
        let built = loop_keeps("states", "s", cond, "infrastructure += 1");
        let ids = q.filter("states", "s", cond).unwrap();
        assert_eq!(ids, built, "{cond}");
        assert!(!ids.is_empty(), "{cond} keeps nothing: a weak test");
        // By kind name too.
        assert_eq!(q.filter("State", "s", cond).unwrap(), built, "{cond}");
    }
}

#[test]
fn filter_over_provinces_and_countries() {
    let game = game();
    let pack = pack();
    let q = GameQuery::new(&game, &pack);
    let ids = q
        .filter("provinces", "p", "p.coastal && p.state.owner == BEL")
        .unwrap();
    // Coastal: every fifth province; BEL owns states 1, 5, 9, … (provinces
    // 1-2, 9-10, 17-18, 25-26, …).
    assert_eq!(ids, ["10", "25", "50", "65"]);
    let tags = q
        .filter("countries", "c", "c.id == \"BEL\" || c.id == \"FRA\"")
        .unwrap();
    assert_eq!(tags, ["BEL", "FRA"]);
}

#[test]
fn checker_records_what_each_loop_kept() {
    let src = "event E for Country BEL {\n    immediate {\n        for (s in states where (s.owner == BEL && s.coastal)) { s.infrastructure += 1 }\n    }\n}\n";
    let mut inp = input(&[("main", src)]);
    inp.game = game();
    let out = check(&inp);
    assert_clean(&out);
    let at = src.find("s.owner").unwrap() as u32;
    let f = out
        .symbols
        .filter_at(march_diagnostics::FileId(0), at)
        .expect("a recorded filter");
    assert_eq!(f.var, "s");
    assert_eq!(f.kind.as_deref(), Some("State"));
    assert_eq!(f.total, 40);
    assert_eq!(f.runs, 1);
    assert!(!f.unknown);
    assert_eq!(f.ids, ["9", "21", "33"]);
    assert_eq!(
        &src[f.filter.start as usize..f.filter.end as usize],
        "s.owner == BEL && s.coastal"
    );
    assert!(src[f.span.start as usize..f.span.end as usize].starts_with("for (s in states"));
    // The cursor anywhere in the `for` finds it; outside it does not.
    assert!(
        out.symbols
            .filter_at(march_diagnostics::FileId(0), 3)
            .is_none()
    );
}

#[test]
fn comptime_loops_are_recorded_too() {
    let src = "comptime fn coastal() -> List<Int> {\n    var out: List<Int> = []\n    for (s in states where (s.coastal && s.owner == HOL)) {\n        out = out + [s.id]\n    }\n    return out\n}\nstatic assert(len(coastal()) == 3)\n";
    let mut inp = input(&[("main", src)]);
    inp.game = game();
    let out = check(&inp);
    assert_clean(&out);
    let f = &out.symbols.filters;
    assert_eq!(f.len(), 1, "{f:#?}");
    assert_eq!(f[0].ids, ["6", "18", "30"]);
    assert_eq!(f[0].runs, 1, "the generic pass is not recorded");
}

#[test]
fn generic_pass_is_not_recorded() {
    // `minId` is unknown while the body is checked generically: that pass
    // must not record "nothing matches".
    let src = "effect boost(minId: Int) {\n    for (s in states where (s.id > minId && s.owner == LUX)) { s.infrastructure += 1 }\n}\nevent E for Country BEL {\n    immediate { boost(20) }\n}\n";
    let mut inp = input(&[("main", src)]);
    inp.game = game();
    let out = check(&inp);
    assert_clean(&out);
    let f = &out.symbols.filters;
    assert_eq!(f.len(), 1, "{f:#?}");
    assert_eq!(f[0].runs, 1);
    assert_eq!(f[0].ids, ["23", "27", "31", "35", "39"]);
}

#[test]
fn specialisations_union() {
    let src = "effect boost(lo: Int, hi: Int) {\n    for (s in states where (s.id >= lo && s.id <= hi && s.coastal)) { s.infrastructure += 1 }\n}\nevent E for Country BEL {\n    immediate {\n        boost(1, 10)\n        boost(20, 30)\n    }\n}\n";
    let mut inp = input(&[("main", src)]);
    inp.game = game();
    let out = check(&inp);
    assert_clean(&out);
    let f = &out.symbols.filters;
    assert_eq!(f.len(), 1, "{f:#?}");
    assert_eq!(f[0].runs, 2);
    assert_eq!(f[0].ids, ["3", "6", "9", "21", "24", "27", "30"]);
}

#[test]
fn runtime_filter_is_not_recorded() {
    // `ownedStates` is iterated in the game: nothing to preview.
    let src = "event E for Country BEL {\n    immediate {\n        for (s in ownedStates where (s.isCoastal)) { s.infrastructure += 1 }\n    }\n}\n";
    let mut inp = input(&[("main", src)]);
    inp.game = game();
    let out = check(&inp);
    assert_clean(&out);
    assert!(out.symbols.filters.is_empty(), "{:#?}", out.symbols.filters);
}

#[test]
fn constraint_names_are_the_candidates() {
    let game = game();
    let pack = pack();
    let q = GameQuery::new(&game, &pack);
    assert_eq!(q.matches("State", "5", "owner == BEL"), Ok(true));
    assert_eq!(q.matches("State", "6", "owner == BEL"), Ok(false));
    assert_eq!(
        q.matches("State", "6", "this.owner == HOL && coastal"),
        Ok(true)
    );
    assert_eq!(q.matches("Country", "LUX", "id == \"LUX\""), Ok(true));
    assert_eq!(q.matches("Province", "10", "state.owner == HOL"), Ok(false));
    assert_eq!(q.matches("Province", "10", "state == State(5)"), Ok(true));
    let all = q
        .matching("State", "owner == FRA && continent == africa")
        .unwrap();
    assert_eq!(all, ["32", "36", "40"]);
    // Same answer as the loop.
    assert_eq!(
        all,
        q.filter("states", "s", "s.owner == FRA && s.continent == africa")
            .unwrap()
    );
    // The free functions.
    assert_eq!(
        matches(&game, &pack, "State", "1", "owner == BEL"),
        Ok(true)
    );
    assert_eq!(
        filter_objects(&game, &pack, "states", "s", "s.id < 3").unwrap(),
        ["1", "2"]
    );
}

#[test]
fn bad_constraint_is_an_error() {
    let game = game();
    let pack = pack();
    let q = GameQuery::new(&game, &pack);
    let unknown = q.matches("State", "1", "owner == NOPE").unwrap_err();
    assert!(
        unknown.iter().any(|d| d.message.contains("NOPE")),
        "{unknown:#?}"
    );
    // Spans point into the condition text.
    let d = &unknown[0];
    assert_eq!(d.primary.span.start, 9, "{d:#?}");
    assert_eq!(d.primary.span.end, 13, "{d:#?}");
    let syntax = q.filter("states", "s", "s.owner ==").unwrap_err();
    assert!(!syntax.is_empty());
    // Only known in the game: not a compile-time filter.
    let runtime = q.filter("states", "s", "s.isCoastal").unwrap_err();
    assert!(
        runtime.iter().any(|d| d.message.contains("compile time")),
        "{runtime:#?}"
    );
    let not_bool = q.filter("states", "s", "s.id").unwrap_err();
    assert!(!not_bool.is_empty());
    assert!(q.filter("nothing", "s", "true").is_err());
    assert!(q.matches("State", "999", "true").is_err());
}

#[test]
fn degraded_mode_without_game_data() {
    let game = GameData::default();
    let pack = pack();
    let q = GameQuery::new(&game, &pack);
    assert_eq!(q.filter("states", "s", "s.id < 3"), Ok(Vec::new()));
}

/// Against the installed game (`MARCH_GAME_DIR` or detected): the
/// evaluator equals the build's loops, and a filter over every state is
/// fast. `cargo test --release -p march-sema --test filter -- --ignored
/// --nocapture`.
#[test]
#[ignore = "needs the game installed"]
fn real_game_equals_loops_and_is_fast() {
    use march_gamepack::GamePack;
    use std::time::{Duration, Instant};
    let pack = pack();
    let install = std::env::var_os("MARCH_GAME_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| pack.detect_install())
        .expect("game install");
    let t = Instant::now();
    let game = pack.load_game(Some(&install)).unwrap();
    eprintln!("game data: {:?}", t.elapsed());
    let t = Instant::now();
    let q = GameQuery::new(&game, &pack);
    eprintln!("index: {:?}", t.elapsed());
    let conds = [
        "s.owner == BEL",
        "s.coastal && s.owner == GER",
        "s.continent == europe && !s.coastal",
        "s.id >= 100 && s.id < 200",
        "[BEL, HOL, LUX].contains(s.owner)",
        "s.manpower > 1000000",
    ];
    for cond in conds {
        let src = format!(
            "event E for Country BEL {{\n    immediate {{\n        for (s in states where ({cond})) {{ s.infrastructure += 1 }}\n    }}\n}}\n"
        );
        let mut inp = input(&[("main", &src)]);
        inp.game = game.clone();
        let out = check(&inp);
        assert_clean(&out);
        let recorded = &out.symbols.filters[0].ids;
        let mut best = Duration::MAX;
        let mut ids = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            ids = q.filter("states", "s", cond).unwrap();
            best = best.min(t.elapsed());
        }
        eprintln!(
            "{cond}: {} of {} states in {best:?}",
            ids.len(),
            out.symbols.filters[0].total
        );
        assert_eq!(&ids, recorded, "{cond}");
        assert!(!ids.is_empty(), "{cond}");
        assert!(best < Duration::from_millis(20), "{cond}: {best:?}");
    }
    // Constraints over every province.
    let t = Instant::now();
    let coastal = q
        .matching("Province", "coastal && continent == europe")
        .unwrap();
    eprintln!(
        "{} coastal European provinces in {:?}",
        coastal.len(),
        t.elapsed()
    );
    assert!(!coastal.is_empty());
}
