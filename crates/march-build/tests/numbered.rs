//! Numbered mod objects in the build (contract 2 §5, contract 3 §4): each
//! build records their numbers in `<mod_id>.ids.json`; a number that
//! changed since the last build warns (W0705: saves made before don't
//! match); one that could not be numbered (no game data) stops a build
//! that writes (E0705) but not a check.
mod common;

use common::*;
use march_build::build::{BuildMode, build};
use march_check::Program;
use march_diagnostics::{Diagnostic, FileId, Span};
use march_project::ids::NumberedObject;
use std::fs;

fn state(name: &str, number: u32, degraded: bool) -> NumberedObject {
    NumberedObject {
        display: name.into(),
        kind: "State".into(),
        key: format!("map::{name}"),
        name: name.into(),
        number,
        props: Default::default(),
        span: Span::new(FileId(1), number, number + 1),
        degraded,
    }
}

fn compiler(numbered: Vec<NumberedObject>) -> FakeCompiler {
    FakeCompiler {
        program: Some(Program::default()),
        numbered,
        ..FakeCompiler::default()
    }
}

fn codes(d: &[Diagnostic]) -> Vec<&str> {
    d.iter().map(|d| d.code).collect()
}

#[test]
fn numbers_recorded_and_a_changed_number_warns() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/map.march", "x")]);
    let v = march_build::variant::resolve_variant(
        &p.manifest,
        &march_build::variant::VariantSpec::Default,
        false,
    )
    .unwrap();
    let pack = FakePack::default();
    let two = compiler(vec![
        state("Kempen", 11, false),
        state("NewLimburg", 12, false),
    ]);
    let first = build(&p, &v, &pack, &two, BuildMode::Write).unwrap();
    assert!(first.written, "{:?}", first.diagnostics);
    assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
    let record = fs::read_to_string(tmp.path().join("target/default/widgets.ids.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&record).unwrap();
    assert_eq!(json["numbered"]["State"]["map::Kempen"], 11);
    assert_eq!(json["numbered"]["State"]["map::NewLimburg"], 12);

    // Kempen removed: NewLimburg moves down to 11.
    let one = compiler(vec![state("NewLimburg", 11, false)]);
    let second = build(&p, &v, &pack, &one, BuildMode::Write).unwrap();
    assert_eq!(codes(&second.diagnostics), ["W0705"]);
    let d = &second.diagnostics[0];
    assert!(
        d.message.contains("12") && d.message.contains("11"),
        "{}",
        d.message
    );
    assert_eq!(d.primary.span, Span::new(FileId(1), 11, 12));

    // Same numbers again: quiet.
    let third = build(&p, &v, &pack, &one, BuildMode::Write).unwrap();
    assert!(third.diagnostics.is_empty(), "{:?}", third.diagnostics);
}

#[test]
fn without_game_data_check_is_fine_and_write_is_e0705() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/map.march", "x")]);
    let v = march_build::variant::resolve_variant(
        &p.manifest,
        &march_build::variant::VariantSpec::Default,
        false,
    )
    .unwrap();
    let pack = FakePack::default();
    let c = compiler(vec![state("Kempen", 1, true)]);
    let check = build(&p, &v, &pack, &c, BuildMode::Check).unwrap();
    assert!(check.diagnostics.is_empty(), "{:?}", check.diagnostics);
    let write = build(&p, &v, &pack, &c, BuildMode::Write).unwrap();
    assert_eq!(codes(&write.diagnostics), ["E0705"]);
    assert!(!write.written);
}
