//! Compile-time values: arithmetic and units, durations, strings, lists,
//! enums, game objects (with and without game data).
mod support;

use support::*;

fn asserts(lines: &[&str]) -> String {
    lines
        .iter()
        .map(|l| format!("static assert({l}, \"{}\")\n", l.replace('"', "'")))
        .collect()
}

#[test]
fn arithmetic_and_units_fold() {
    let out = run(&asserts(&[
        "1 + 2 * 3 == 7",
        "7 / 2 == 3",
        "1.5 + 1 == 2.5",
        "5% + 5% == 10%",
        "2 * 5% == 10%",
        "5% * 2 == 0.1 * 100%",
        "2 weeks == 14 days",
        "1 month == 30 days",
        "1 year == 365 days",
        "3 * 35 days == 105 days",
        "-(3) == 0 - 3",
        "70 days / 7 == 10 days",
    ]));
    assert_clean(&out);
}

#[test]
fn percent_plus_fixed_is_e0303() {
    assert_code(&run("const X = 5% + 1.5\n"), "E0303");
}

#[test]
fn days_times_fixed_is_e0303() {
    assert_code(&run("const X = 2 days * 1.5\n"), "E0303");
}

#[test]
fn int_where_days_expected_suggests_days() {
    let out = run("const D: Days = 70\n");
    assert_eq!(
        diag(&out, "E0303").help.as_deref(),
        Some("did you mean `70 days`?")
    );
}

#[test]
fn division_by_zero_and_overflow_are_e0404() {
    assert_code(&run("const X = 1 / 0\n"), "E0404");
    assert_code(&run("const X = 9223372036854775807 + 1\n"), "E0404");
}

#[test]
fn strings_interpolate_and_concatenate() {
    let out = run(&asserts(&[
        "\"a${1 + 1}b\" == \"a2b\"",
        "\"x\" + \"y\" == \"xy\"",
        "\"${5%}\" == \"0.05\"",
        "\"${30 days}\" == \"30\"",
        "\"${Ideology.Democratic}\" == \"democratic\"",
        "len(\"héllo\") == 5",
    ]));
    assert_clean(&out);
}

#[test]
fn lists_index_len_contains_concat_range() {
    let out = run(&asserts(&[
        "[1, 2, 3][1] == 2",
        "len([1, 2, 3]) == 3",
        "[1, 2].contains(2)",
        "len([1] + [2, 3]) == 3",
        "len(range(0, 5)) == 5",
        "range(2, 4)[1] == 3",
    ]));
    assert_clean(&out);
}

#[test]
fn list_index_out_of_range_is_e0404() {
    assert_code(&run("const X = [1][3]\n"), "E0404");
}

#[test]
fn comptime_while_and_vars() {
    let src = "comptime fn sum(n: Int) -> Int {\n    var total = 0\n    var i = 0\n    while (i < n) {\n        i += 1\n        total += i\n    }\n    return total\n}\nstatic assert(sum(4) == 10)\n";
    assert_clean(&run(src));
}

#[test]
fn endless_while_is_e0404() {
    let src = "comptime fn f() -> Int {\n    var i = 0\n    while (true) {\n        i += 1\n    }\n    return i\n}\nconst X = f()\n";
    assert_code(&run(src), "E0404");
}

#[test]
fn enum_values_by_path_and_bare_name() {
    let out = run(&asserts(&[
        "Ideology.Democratic == Democratic",
        "Ideology.Fascist != Democratic",
    ]));
    assert_clean(&out);
}

#[test]
fn degraded_mode_accepts_objects_with_one_warning_each() {
    let src = "const A = BEL\nconst B = BEL\nconst S = State(6)\nconst T = State(6)\n";
    let out = run(src);
    assert_clean(&out);
    let w: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "W0301")
        .collect();
    assert_eq!(w.len(), 2, "{w:#?}");
}

#[test]
fn degraded_mode_comptime_lists_are_empty() {
    assert_clean(&run(
        "static assert(len(states) == 0)\nstatic assert(len(countries) == 0)\n",
    ));
}

#[test]
fn game_data_checks_objects() {
    let out = run_game("const A = BEL\nconst S = State(6)\n");
    assert_clean(&out);
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert_code(&run_game("const X = State(99)\n"), "E0201");
    assert_code(&run_game("const X = XYZ\n"), "E0201");
}

#[test]
fn game_data_lists_and_object_properties() {
    let out = run_game(&asserts(&[
        "len(states) == 3",
        "len(countries) == 2",
        "State(6).name == \"Brabant\"",
        "State(6).owner == BEL",
        "State(8).owner != BEL",
    ]));
    assert_clean(&out);
}

#[test]
fn predeclared_object_names_from_march_name() {
    let mut inp = input(&[("main", "static assert(Brabant == State(6))\n")]);
    let mut game = game_data();
    game.objects.get_mut("State").unwrap()[0]
        .props
        .insert("march_name".into(), "Brabant".into());
    inp.game = game;
    assert_clean(&check(&inp));
}

#[test]
fn runtime_values_are_rejected_in_lists() {
    assert_code(&run("const L = [BEL.stability]\n"), "E0401");
}

#[test]
fn comparing_mismatched_types_is_e0302() {
    assert_code(&run("const X = 1 == \"a\"\n"), "E0302");
}

#[test]
fn scope_comparison_known_only_in_the_game_is_not_const() {
    // `controller` is not in the game files: only the game knows it.
    assert_code(
        &run_game("static assert(State(6).controller == BEL)\n"),
        "E0401",
    );
}

#[test]
fn where_filter_over_a_comptime_list_reads_game_data_in_effects() {
    let out = run_game(
        "event E for Country BEL {\n    immediate {\n        for (s in states where (s.owner == BEL)) { s.infrastructure += 1 }\n    }\n}\n",
    );
    assert_clean(&out);
    let text = format!("{:?}", decl(&out, "m.1").blocks["immediate"]);
    assert!(
        text.contains("Literal(\"6\")") && text.contains("Literal(\"7\")"),
        "{text}"
    );
    assert!(!text.contains("Literal(\"8\")"), "{text}");
}

#[test]
fn percent_times_percent_is_e0303() {
    assert_code(&run("const X = 5% * 5%\n"), "E0303");
}

#[test]
fn snake_case_game_call_suggests_camel_case() {
    let out = run("event E for Country BEL {\n    immediate { add_political_power(5) }\n}\n");
    let d = diag(&out, "E0201");
    assert!(
        d.help
            .as_deref()
            .unwrap_or("")
            .contains("`addPoliticalPower`"),
        "{d:#?}"
    );
}

#[test]
fn paradox_and_suggests_double_ampersand() {
    for src in [
        "trigger t() -> Bool {\n    return atWar AND stability > 5%\n}\n",
        "effect e() {\n    if (atWar OR stability > 5%) { politicalPower += 1 }\n}\n",
    ] {
        let (_, diags) = march_syntax::parse(march_diagnostics::FileId(0), src);
        assert!(
            diags.iter().any(|d| {
                let h = d.help.as_deref().unwrap_or("");
                h.contains("`&&`") || h.contains("`||`")
            }),
            "{diags:#?}"
        );
    }
}
