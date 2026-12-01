//! Fixes for friction the showcase mod ran into: imports of declarations by
//! name, visibility of nested declarations and `extend` members, Bool
//! variables, bare method calls, calls in other scopes.
mod support;

use march_ir::ir::{IrArg, IrEffect, IrTrigger};
use march_pdx::PdxValue;
use support::*;

const EVENTS: &str = "pub event DeManPlan for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" { politicalPower += 1 }\n}\n";

#[test]
fn import_event_by_name() {
    let out = check(&input(&[
        ("events.politics", EVENTS),
        (
            "main",
            "import events.politics.{DeManPlan}\nevent E for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" { fire(DeManPlan) }\n}\n",
        ),
    ]));
    assert_clean(&out);
}

#[test]
fn import_by_name_from_a_later_module() {
    // `a` sorts before `z.events`: its imports are resolved before the
    // declarations of `z.events` got their names.
    let out = check(&input(&[
        ("z.events", EVENTS),
        (
            "a",
            "import z.events.DeManPlan\nevent E for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" { fire(DeManPlan) }\n}\n",
        ),
    ]));
    assert_clean(&out);
}

#[test]
fn import_of_focus_of_a_public_tree_by_name() {
    let out = check(&input(&[
        (
            "tree",
            "pub focusTree T for BEL {\n    focus A { name = \"A\" }\n}\n",
        ),
        (
            "main",
            "import tree.{A}\nevent E for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" when (paradox { has_completed_focus = ${A} }) { politicalPower += 1 }\n}\n",
        ),
    ]));
    assert_clean(&out);
}

#[test]
fn import_of_unknown_name_still_e0201() {
    let out = check(&input(&[
        ("events.politics", EVENTS),
        ("main", "import events.politics.{Nope}\n"),
    ]));
    assert_eq!(
        diag(&out, "E0201").message,
        "module `events.politics` has no item `Nope`"
    );
}

#[test]
fn import_of_private_event_is_e0202() {
    let out = check(&input(&[
        ("events.politics", &EVENTS[4..]),
        ("main", "import events.politics.{DeManPlan}\n"),
    ]));
    assert_eq!(
        diag(&out, "E0202").message,
        "`DeManPlan` is private to module `events.politics`; mark it `pub`"
    );
}

#[test]
fn pub_focus_inside_a_private_tree_is_importable() {
    let out = check(&input(&[
        (
            "tree",
            "focusTree T for BEL {\n    pub focus A { name = \"A\" }\n    focus B { name = \"B\" }\n}\n",
        ),
        ("main", "import tree.{A}\nimport tree.{B}\n"),
    ]));
    let errs = errors(&out);
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(
        errs[0].message,
        "`B` is private to module `tree`; mark it `pub`"
    );
}

#[test]
fn private_extend_method_from_another_module_says_private() {
    let out = check(&input(&[
        (
            "common",
            "extend Country {\n    var hidden: Int = 0\n    effect secret() { politicalPower += 1 }\n}\n",
        ),
        ("main", &in_option("this.secret()\nthis.hidden += 1")),
    ]));
    let msgs: Vec<&str> = errors(&out).iter().map(|d| d.message.as_str()).collect();
    assert!(
        msgs.contains(&"`secret` is private to module `common`; mark it `pub`"),
        "{msgs:#?}"
    );
    assert!(
        msgs.contains(&"`hidden` is private to module `common`; mark it `pub`"),
        "{msgs:#?}"
    );
    assert!(out.diagnostics.iter().all(|d| d.code != "E0301"));
}

#[test]
fn pub_on_one_extend_member() {
    let out = check(&input(&[
        (
            "common",
            "extend Country {\n    pub var shown: Int = 0\n    pub effect open() { politicalPower += 1 }\n}\n",
        ),
        ("main", &in_option("this.open()\nshown += 1")),
    ]));
    assert_clean(&out);
}
