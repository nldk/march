//! Schema entry `scopes by object`: a `name object T` declaration's body
//! is typed by the scopes the pack data gives its object (`[[object]]`,
//! contract 2 §4.10): `this`, `root`, `from`, and named aliases.
mod support;

use march_diagnostics::FileId;
use march_ir::ir::{IrEffect, IrScopeRef};
use support::*;

/// A construct of its own (not the pack's `on`), over the pack's
/// `OnAction` objects.
const LIB: &str = r#"
construct reaction {
    name object OnAction
    scopes by object
    body: effect
    lower with hook "reaction"
}
"#;

const BAD_LIB: &str = r#"
construct badScopes {
    name id prefixed
    scopes by object
    body: effect
    lower with hook "badScopes"
}
"#;

fn run_with(lib_text: &str, text: &str) -> march_sema::CheckOutput {
    let mut inp = input(&[("main", text)]);
    let mut lib = pack_source(lib_text);
    lib.file = FileId(98);
    lib.ast = parse(FileId(98), lib_text);
    lib.path = "lib/reaction.march".into();
    inp.pack_lib.push(lib);
    check(&inp)
}

fn run_lib(text: &str) -> march_sema::CheckOutput {
    run_with(LIB, text)
}

fn body<'o>(out: &'o march_sema::CheckOutput, id: &str) -> &'o Vec<IrEffect> {
    effects(out, id, "body")
}

fn scoped_target(e: &IrEffect) -> &IrScopeRef {
    match e {
        IrEffect::Scoped { target, .. } => target,
        other => panic!("not scoped: {other:?}"),
    }
}

#[test]
fn this_and_from_are_typed_by_the_object() {
    let out =
        run_lib("reaction warDeclared {\n    addStability(1%)\n    from.addStability(5%)\n}\n");
    assert_clean(&out);
    let e = body(&out, "on_declare_war");
    assert!(matches!(&e[0], IrEffect::Call { game_name, .. } if game_name == "add_stability"));
    assert_eq!(scoped_target(&e[1]), &IrScopeRef::From);

    // `from` is a Country: a State link is a type error.
    let out = run_lib("reaction warDeclared {\n    from.owner.addStability(5%)\n}\n");
    assert!(!errors(&out).is_empty(), "{:?}", codes(&out));
}

#[test]
fn aliases_name_this_from_and_from_from() {
    let out = run_lib(
        "reaction stateControlChanged {\n    newController.addStability(1%)\n    oldController.addStability(-1%)\n    state.addCoreOf(BEL)\n}\n",
    );
    assert_clean(&out);
    let e = body(&out, "on_state_control_changed");
    // An alias of `this` is `ROOT` (the same scope here), right at any depth.
    assert_eq!(scoped_target(&e[0]), &IrScopeRef::Root);
    assert_eq!(scoped_target(&e[1]), &IrScopeRef::From);
    assert_eq!(
        scoped_target(&e[2]),
        &IrScopeRef::Path(vec!["FROM.FROM".into()])
    );
    // `state` is a State: a Country effect on it is a scope error.
    let out = run_lib("reaction stateControlChanged {\n    state.addStability(1%)\n}\n");
    assert!(!errors(&out).is_empty(), "{:?}", codes(&out));
}

/// `root` differs from `this` when the data says so (`this` = the invaded
/// state, `root` = the invading country).
#[test]
fn root_can_differ_from_this() {
    let out = run_lib(
        "reaction navalInvasion {\n    root.addStability(1%)\n    invader.addStability(1%)\n    addCoreOf(BEL)\n    invadedState.addCoreOf(BEL)\n}\n",
    );
    assert_clean(&out);
    let e = body(&out, "on_naval_invasion");
    assert_eq!(scoped_target(&e[0]), &IrScopeRef::Root);
    assert_eq!(scoped_target(&e[1]), &IrScopeRef::Root);
    // `this` (the state) is not ROOT here: its alias is the body's scope.
    assert!(matches!(&e[2], IrEffect::Call { .. }), "{:?}", e[2]);
    assert!(matches!(&e[3], IrEffect::Call { .. }), "{:?}", e[3]);
    // A Country effect on `this` is a scope error.
    let out = run_lib("reaction navalInvasion {\n    addStability(1%)\n}\n");
    assert!(!errors(&out).is_empty(), "{:?}", codes(&out));
}

/// `this = "none"`: the body runs in no scope; game objects still work.
#[test]
fn an_object_without_a_scope() {
    let out = run_lib("reaction startup {\n    BEL.addStability(1%)\n}\n");
    assert_clean(&out);
    let out = run_lib("reaction startup {\n    addStability(1%)\n}\n");
    assert!(!errors(&out).is_empty(), "{:?}", codes(&out));
}

/// Aliases are names in the body: a local of the same name shadows them
/// inside its block only, and they are unknown elsewhere.
#[test]
fn aliases_stay_in_their_declaration() {
    let out = run_lib(
        "reaction warDeclared {\n    defender.addStability(1%)\n}\n\nevent E for Country {\n    title = \"T\"\n    option \"O\" { defender.addStability(1%) }\n}\n",
    );
    assert_code(&out, "E0201");
}

/// `scopes by object` needs `name object <Enum>` (E0302 in the pack lib).
#[test]
fn scopes_by_object_needs_an_enum_name() {
    let out = run_with(BAD_LIB, "");
    assert_code(&out, "E0302");
}
