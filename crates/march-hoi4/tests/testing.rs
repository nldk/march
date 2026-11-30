//! Hook "testRunner": all tests in one hidden event (`march test`).
use common::ir::*;
use common::{lower, script};
use march_gamepack::GamePack;
use march_ir::ir::{IrBlock, IrDecl, IrScopeRef};

mod common;

fn expect(t: march_ir::ir::IrTrigger) -> IrDecl {
    let mut e = decl("expect", "");
    e.blocks.insert("body".into(), IrBlock::Trigger(t));
    e
}

fn test(id: &str, target: Option<&str>) -> IrDecl {
    let mut t = decl("test", id);
    t.for_scope = Some("Country".into());
    t.for_target = target.map(|s| IrScopeRef::Literal(s.into()));
    t
}

fn runner(tests: Vec<IrDecl>) -> IrDecl {
    let mut r = decl("testRunner", "m_tests.1");
    r.fields.insert("run".into(), text("abc"));
    r.children = tests;
    r
}

#[test]
fn runner_snapshot_one_test() {
    let mut t = test("m__Factories", Some("BEL"));
    t.blocks
        .insert("setup".into(), IrBlock::Effect(vec![pp(50)]));
    t.children.push(expect(trig("has_war", "no")));
    t.children.push(expect(stability_below(300)));
    let out = lower("testRunner", &input(runner(vec![t]), vec![])).unwrap();
    let (path, text) = script(&out);
    assert_eq!(path, "events/m_tests.txt");
    assert_eq!(
        text,
        "add_namespace = m_tests\n\
         country_event = {\n\
         \tid = m_tests.1\n\
         \thidden = yes\n\
         \tis_triggered_only = yes\n\
         \timmediate = {\n\
         \t\tlog = \"MARCH_TEST BEGIN abc\"\n\
         \t\tBEL = {\n\
         \t\t\tadd_political_power = 50\n\
         \t\t\tif = {\n\
         \t\t\t\tlimit = {\n\
         \t\t\t\t\thas_war = no\n\
         \t\t\t\t}\n\
         \t\t\t\tlog = \"MARCH_TEST m__Factories 1 PASS\"\n\
         \t\t\t}\n\
         \t\t\telse = {\n\
         \t\t\t\tlog = \"MARCH_TEST m__Factories 1 FAIL\"\n\
         \t\t\t}\n\
         \t\t\tif = {\n\
         \t\t\t\tlimit = {\n\
         \t\t\t\t\thas_stability < 0.3\n\
         \t\t\t\t}\n\
         \t\t\t\tlog = \"MARCH_TEST m__Factories 2 PASS\"\n\
         \t\t\t}\n\
         \t\t\telse = {\n\
         \t\t\t\tlog = \"MARCH_TEST m__Factories 2 FAIL\"\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tlog = \"MARCH_TEST END abc\"\n\
         \t}\n\
         }\n"
    );
    assert!(out.loc.is_empty());
}

#[test]
fn runner_without_target_runs_inline_and_in_order() {
    let mut a = test("m__A", None);
    a.children.push(expect(trig("has_war", "no")));
    let mut b = test("m__B", Some("GER"));
    b.children.push(expect(trig("has_war", "yes")));
    let out = lower("testRunner", &input(runner(vec![a, b]), vec![])).unwrap();
    let (_, text) = script(&out);
    let a_at = text.find("MARCH_TEST m__A 1 PASS").unwrap();
    let b_at = text.find("MARCH_TEST m__B 1 PASS").unwrap();
    assert!(a_at < b_at, "{text}");
    assert!(text.contains("\t\tif = {\n\t\t\tlimit"), "inline: {text}");
    assert!(text.contains("\t\tGER = {\n"), "{text}");
    assert!(!text.contains("BEL"), "{text}");
}

#[test]
fn test_without_expect_is_e1315() {
    let mut t = test("m__Empty", Some("BEL"));
    t.span = sp(7);
    t.blocks
        .insert("setup".into(), IrBlock::Effect(vec![pp(1)]));
    let err = lower("testRunner", &input(runner(vec![t]), vec![])).unwrap_err();
    assert_eq!(err.len(), 1);
    assert_eq!(err[0].code, "E1315");
    assert_eq!(err[0].primary.span, sp(7));
}

#[test]
fn pack_declares_test_rules() {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let rules = pack.check_rules().unwrap().tests.as_ref().unwrap();
    assert_eq!(rules.construct, "test");
    assert_eq!(rules.expect, "expect");
    assert!(pack.hook(&rules.runner_hook).is_some());
    assert_eq!(rules.command("m"), "event m_tests.1");
    assert_eq!(rules.log, "logs/game.log");
}
