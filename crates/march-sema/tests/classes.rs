//! Compile-time blocks that generate declarations, and classes.
mod support;

use march_ir::ir::{IrClause, RefExpr};
use support::*;

const BRANCH: &str = r#"
class IndustryBranch(state: State, start: Focus) {
    focus Infra requires (start) {
        name = "Infrastructure in ${state.name}"
        time = 35 days
        reward { state.infrastructure += 1 }
    }
    focus Factories requires (Infra) {
        name = "Factories in ${state.name}"
        reward { state.civilianFactories += 2 }
    }
}

class CoastalBranch(state: State, start: Focus) : IndustryBranch(state, start) {
    focus Dockyard requires (Factories) {
        name = "Dockyard in ${state.name}"
        reward { state.dockyards += 1 }
    }
}
"#;

fn requires(out: &march_sema::CheckOutput, id: &str) -> RefExpr {
    match &decl(out, id).clauses["requires"] {
        IrClause::Refs(r) => r.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn class_instances_get_instance_ids_and_sibling_refs() {
    let src = format!(
        "{BRANCH}focusTree T for BEL {{\n    focus Industry {{ name = \"I\" }}\n    IndustryBranch(State(6), Industry)\n    IndustryBranch(State(7), Industry)\n}}\n"
    );
    let out = run_game(&src);
    assert_clean(&out);
    assert_eq!(
        requires(&out, "m__IndustryBranch_6_Infra"),
        RefExpr::Id("m__Industry".into())
    );
    assert_eq!(
        requires(&out, "m__IndustryBranch_6_Factories"),
        RefExpr::Id("m__IndustryBranch_6_Infra".into())
    );
    assert_eq!(
        requires(&out, "m__IndustryBranch_7_Factories"),
        RefExpr::Id("m__IndustryBranch_7_Infra".into())
    );
    let march_codegen::Item::Decl { loc, .. } = &out.items[0] else {
        panic!()
    };
    assert!(loc.iter().any(|l| l.text == "Infrastructure in Brabant"));
}

#[test]
fn subclass_entries_follow_base_entries_under_the_subclass_name() {
    let src = format!(
        "{BRANCH}focusTree T for BEL {{\n    focus Industry {{ name = \"I\" }}\n    CoastalBranch(State(7), Industry)\n}}\n"
    );
    let out = run_game(&src);
    assert_clean(&out);
    let ids: Vec<_> = decl(&out, "m__T")
        .children
        .iter()
        .map(|c| c.generated_id.clone())
        .collect();
    assert_eq!(
        ids,
        vec![
            "m__Industry",
            "m__CoastalBranch_7_Infra",
            "m__CoastalBranch_7_Factories",
            "m__CoastalBranch_7_Dockyard"
        ]
    );
    assert_eq!(
        requires(&out, "m__CoastalBranch_7_Dockyard"),
        RefExpr::Id("m__CoastalBranch_7_Factories".into())
    );
}

#[test]
fn same_instance_twice_is_e0701() {
    let src = format!(
        "{BRANCH}focusTree T for BEL {{\n    focus Industry {{ name = \"I\" }}\n    IndustryBranch(State(6), Industry)\n    IndustryBranch(State(6), Industry)\n}}\n"
    );
    assert_code(&run_game(&src), "E0701");
}

#[test]
fn runtime_class_argument_is_e0401() {
    let src = "class C(p: Percent) {\n}\nfocusTree T for BEL {\n    C(BEL.stability)\n}\n";
    assert_code(&run(src), "E0401");
}

#[test]
fn class_methods_and_constants_at_compile_time() {
    let src = "class Tier(n: Int) {\n    const Double = n * 2\n    comptime fn cost() -> Days {\n        return n * 7 days\n    }\n}\nclass Big(n: Int) : Tier(n) {\n    comptime fn cost() -> Days {\n        return n * 14 days\n    }\n}\nstatic assert(Tier(3).cost() == 21 days)\nstatic assert(Tier(3).Double == 6)\nstatic assert(Big(3).cost() == 42 days)\nstatic assert(Big(3).n == 3)\n";
    assert_clean(&run(src));
}

#[test]
fn comptime_loop_over_states_generates_focuses() {
    let src = "const Bonus = 1\nfocusTree T for BEL {\n    comptime {\n        for (state in states where (state.owner == BEL)) {\n            focus \"Develop_${state.name}\" {\n                name = \"Develop ${state.name}\"\n                reward { state.civilianFactories += Bonus }\n            }\n        }\n    }\n}\n";
    let out = run_game(src);
    assert_clean(&out);
    let ids: Vec<_> = decl(&out, "m__T")
        .children
        .iter()
        .map(|c| c.generated_id.clone())
        .collect();
    assert_eq!(ids, vec!["m__Develop_Brabant", "m__Develop_Flanders"]);
    // degraded mode: nothing generated, no errors
    let out = run(src);
    assert_clean(&out);
    assert!(decl(&out, "m__T").children.is_empty());
}

#[test]
fn top_level_comptime_block_emits_top_level_declarations() {
    let src = "comptime {\n    for (i in range(1, 3)) {\n        event \"Ev${i}\" for Country BEL {\n            title = \"Event ${i}\"\n        }\n    }\n}\n";
    let out = run(src);
    assert_clean(&out);
    assert_eq!(decls(&out).len(), 2);
    assert_eq!(out.ids.get("main::Ev2"), Some(2));
}

#[test]
fn comptime_generated_duplicates_are_e0701() {
    let src = "focusTree T for BEL {\n    comptime {\n        for (i in [1, 1]) {\n            focus \"F${i}\" { name = \"F\" }\n        }\n    }\n}\n";
    assert_code(&run(src), "E0701");
}

#[test]
fn class_with_effects_pasted_into_an_effect_block() {
    let src = "class Boost(n: Int) {\n    politicalPower += n\n}\nevent E for Country BEL {\n    option \"O\" {\n        Boost(5)\n    }\n}\n";
    let out = run(src);
    assert_clean(&out);
    assert_eq!(option_effects(&out, "m.1").len(), 1);
}

#[test]
fn class_instantiated_at_top_level_via_comptime() {
    let src = "class Pair(n: Int) {\n    event \"A${n}\" for Country BEL {}\n    event \"B${n}\" for Country BEL {}\n}\ncomptime {\n    Pair(1)\n}\n";
    let out = run(src);
    assert_clean(&out);
    assert_eq!(decls(&out).len(), 2);
    assert_eq!(out.ids.get("main::Pair_1_A1"), Some(1));
}

#[test]
fn unknown_base_class_is_e0201() {
    let src = "class A(n: Int) : Missing(n) {\n}\nconst X = A(1)\n";
    assert_code(&run(src), "E0201");
}

/// Checks `src` on another thread; fails if it takes more than 20 s
/// (the checker hung).
fn run_bounded(src: &str) -> march_sema::CheckOutput {
    let src = src.to_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let _ = tx.send(run(&src));
        })
        .unwrap();
    rx.recv_timeout(std::time::Duration::from_secs(20))
        .expect("the checker did not finish (hang)")
}

#[test]
fn mutually_instantiating_classes_are_e0506() {
    let src =
        "class A(n: Int) { B(n) }\nclass B(n: Int) { A(n) }\nfocusTree T for BEL {\n    A(1)\n}\n";
    let out = run_bounded(src);
    let d = diag(&out, "E0506");
    assert!(d.message.contains("A → B → A"), "{}", d.message);
}

#[test]
fn self_instantiating_class_is_e0506() {
    let src = "class C(n: Int) { C(n) }\nfocusTree T for BEL {\n    C(1)\n}\n";
    assert_code(&run_bounded(src), "E0506");
}

#[test]
fn unbounded_class_recursion_hits_the_depth_limit() {
    let src = "class C(n: Int) { C(n + 1) }\nfocusTree T for BEL {\n    C(1)\n}\n";
    assert_code(&run_bounded(src), "E0504");
}

#[test]
fn class_recursion_with_a_base_case_works() {
    let src = "class Chain(n: Int) {\n    focus \"F${n}\" { name = \"F\" }\n    @if(n > 1) { Chain(n - 1) }\n}\nfocusTree T for BEL {\n    Chain(3)\n}\n";
    let out = run_bounded(src);
    assert_clean(&out);
}

#[test]
fn exponential_comptime_work_is_e0404() {
    let src = "comptime fn grow(s: String, n: Int) -> String {\n    if (n == 0) { return s }\n    return grow(s + s, n - 1)\n}\nconst X = len(grow(\"ab\", 40))\n";
    let out = run_bounded(src);
    let d = diag(&out, "E0404");
    assert!(
        d.message.contains("too long") || d.message.contains("limit"),
        "{}",
        d.message
    );
}

#[test]
fn comptime_step_budget_is_e0404() {
    let src = "comptime fn fib(n: Int) -> Int {\n    if (n < 2) { return n }\n    return fib(n - 1) + fib(n - 2)\n}\nconst X = fib(40)\n";
    assert_code(&run_bounded(src), "E0404");
}
