//! Modules, imports, visibility, conditions, constants, extern, static assert.
mod support;

use march_diagnostics::Severity;
use support::*;

#[test]
fn unknown_name_is_e0201() {
    let out = run("const A = B\n");
    assert_eq!(diag(&out, "E0201").message, "unknown name `B`");
}

#[test]
fn import_of_private_item_is_e0202() {
    let out = check(&input(&[
        ("lib", "const Hidden = 1\npub const Shown = 2\n"),
        ("main", "import lib.{Hidden}\n"),
    ]));
    assert_code(&out, "E0202");
}

#[test]
fn imported_public_items_and_module_alias_resolve() {
    let out = check(&input(&[
        (
            "util.nums",
            "pub const Shown = 2\npub comptime fn twice(x: Int) -> Int {\n    return x * 2\n}\n",
        ),
        (
            "main",
            "import util.nums\nimport util.nums.{Shown}\nstatic assert(Shown == 2)\nstatic assert(nums.Shown == 2)\nstatic assert(nums.twice(3) == 6)\n",
        ),
    ]));
    assert_clean(&out);
}

#[test]
fn private_item_through_module_alias_is_e0202() {
    let out = check(&input(&[
        ("lib", "const Hidden = 1\n"),
        ("main", "import lib\nconst X = lib.Hidden\n"),
    ]));
    assert_code(&out, "E0202");
}

#[test]
fn unknown_module_is_e0201() {
    let out = run("import nowhere.at_all\n");
    assert_code(&out, "E0201");
}

#[test]
fn project_module_shadowing_a_library_warns_w0201() {
    let mut inp = input(&[
        ("focus_utils", "pub const X = 1\n"),
        ("main", "import focus_utils\n"),
    ]);
    inp.libraries = vec!["focus_utils".into()];
    let out = check(&inp);
    assert_eq!(diag(&out, "W0201").severity, Severity::Warning);
}

#[test]
fn duplicate_item_is_e0203() {
    let out = run("const A = 1\nconst A = 2\n");
    assert_code(&out, "E0203");
}

#[test]
fn alternative_consts_under_if_debug_do_not_clash() {
    let src = "@if(debug) {\n    const X = 1\n}\n@if(!debug) {\n    const X = 2\n}\nstatic assert(X == 2, \"release\")\n";
    assert_clean(&run(src));
    let out = run_debug(src);
    assert_eq!(diag(&out, "E0402").message, "release");
    assert!(!codes(&out).contains(&"E0203"));
}

#[test]
fn if_mod_follows_the_variant() {
    let src = "@if(mod(\"kr\")) {\n    static assert(false, \"kr on\")\n}\n";
    assert!(!run(src).has_errors());
    let mut inp = input(&[("main", src)]);
    inp.variant.mods = vec!["kr".into()];
    assert_eq!(diag(&check(&inp), "E0402").message, "kr on");
}

#[test]
fn debug_only_items_are_dropped_in_release() {
    let src = "@debugOnly\nevent D for Country BEL {\n    title = \"T\"\n}\n";
    assert!(run(src).items.is_empty());
    assert_eq!(run_debug(src).items.len(), 1);
}

#[test]
fn static_assert_failure_is_e0402_with_message() {
    let out = run("static assert(1 > 2, \"too big\")\n");
    assert_eq!(diag(&out, "E0402").message, "too big");
}

#[test]
fn static_assert_on_runtime_value_is_e0401() {
    let out = run("static assert(BEL.stability > 1%)\n");
    assert_code(&out, "E0401");
}

#[test]
fn const_cycle_is_e0405() {
    let out = run("const A = B\nconst B = A\n");
    assert_code(&out, "E0405");
}

#[test]
fn const_with_runtime_value_is_e0401() {
    let out = run("const S = BEL.stability\n");
    assert_code(&out, "E0401");
}

#[test]
fn const_type_annotation_is_checked() {
    let out = run("const P: Percent = 5\n");
    let d = diag(&out, "E0303");
    assert_eq!(d.help.as_deref(), Some("did you mean `5%`?"));
}

#[test]
fn extern_event_is_an_event_reference_with_its_game_name() {
    let out = run(&in_option("fire(KrCrisis)").replace(
        "event E",
        "extern event KrCrisis = \"kaiserreich.123\"\nevent E",
    ));
    assert_clean(&out);
    let eff = option_effects(&out, "m.1");
    let text = format!("{eff:?}");
    assert!(text.contains("kaiserreich.123"), "{text}");
}

#[test]
fn extern_flag_defaults_to_its_march_name() {
    let src = "extern flag some_flag: Country\nevent E for Country BEL {\n    when (hasFlag(some_flag))\n}\n";
    let out = run(src);
    assert_clean(&out);
    let e = decl(&out, "m.1");
    assert!(format!("{:?}", e.clauses["when"]).contains("some_flag"));
}

#[test]
fn misplaced_file_attribute_is_e0609() {
    let out = run("@file(\"x.txt\")\nconst A = 1\n");
    assert_code(&out, "E0609");
}

#[test]
fn top_level_raw_with_file_becomes_a_raw_item() {
    let out = run("const N = 3\n@file(\"common/x.txt\")\nparadox {\n    a = ${N}\n}\n");
    assert_clean(&out);
    match &out.items[0] {
        march_codegen::Item::Raw { path, text, .. } => {
            assert_eq!(path, "common/x.txt");
            assert!(text.contains("a = 3"), "{text}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn deprecated_function_warns_at_each_use() {
    let src = format!(
        "@deprecated(\"use b\")\neffect a() {{\n    politicalPower += 1\n}}\n{}",
        in_option("a()\na()")
    );
    let out = run(&src);
    assert_clean(&out);
    let w: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "W0501")
        .collect();
    assert_eq!(w.len(), 2);
    assert_eq!(w[0].message, "`a` is deprecated: use b");
}
