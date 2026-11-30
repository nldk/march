//! `lower with comptime fn`: the checker runs the pack's lowering function and
//! emits `Item::Lowered`.
mod support;

use march_codegen::Item;
use support::*;

const NOTE_LIB: &str = r#"
construct note {
    name id prefixed
    field text: String
    block run: effect
    lower with comptime fn lowerNote
}

comptime fn lowerNote(decl: Decl) -> Lowered {
    return Lowered("common/notes/${decl.id}.txt", paradox {
        ${decl.id} = {
            text = ${decl.field("text")}
            scope = "${decl.keyword}"
            ${decl.block("run")}
        }
    })
}

construct broken {
    name id prefixed
    lower with comptime fn missingFn
}
"#;

fn run_notes(src: &str) -> march_sema::CheckOutput {
    let mut inp = input(&[("main", src)]);
    inp.pack_lib.push(pack_source(NOTE_LIB));
    check(&inp)
}

#[test]
fn comptime_lowering_produces_a_lowered_item() {
    let out =
        run_notes("note Hello {\n    text = \"Hi there\"\n    run { politicalPower += 5 }\n}\n");
    assert_clean(&out);
    let Item::Lowered { output, loc, .. } = &out.items[0] else {
        panic!("{:#?}", out.items)
    };
    assert_eq!(output.files[0].path, "common/notes/m__Hello.txt");
    let text = format!("{:?}", output.files[0].nodes);
    assert!(text.contains("m__Hello = {"), "{text}");
    assert!(text.contains("text = m__Hello.text"), "{text}");
    assert!(text.contains("add_political_power = 5"), "{text}");
    assert_eq!(loc[0].key, "m__Hello.text");
    // The whole thing goes through codegen.
    let cg = march_codegen::generate(&out.codegen_input(MOD), &out.construct_registry(), &pack());
    assert!(cg.diagnostics.is_empty(), "{:#?}", cg.diagnostics);
    assert!(
        cg.files
            .iter()
            .any(|f| f.path == "common/notes/m__Hello.txt")
    );
}

#[test]
fn functions_called_from_lowered_blocks_are_marked_external() {
    let out = run_notes(
        "effect boost() {\n    politicalPower += 1\n}\nnote N {\n    text = \"x\"\n    run { boost() }\n}\n",
    );
    assert_clean(&out);
    assert_eq!(function(&out, "m__boost").external_uses, 1);
}

#[test]
fn missing_lowering_function_is_e0803() {
    assert_code(&run_notes("broken B {}\n"), "E0803");
}

#[test]
fn decl_and_lowered_types_are_pack_only() {
    assert_code(
        &run("comptime fn f(d: Decl) -> Int {\n    return 1\n}\n"),
        "E0201",
    );
}
