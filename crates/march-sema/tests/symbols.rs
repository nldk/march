//! The resolution side table (`CheckOutput::symbols`).
mod support;

use march_diagnostics::{FileId, Span};
use march_sema::symbols::{DefKind, PackKind, RegionMode, Target};
use march_sema::{CheckOutput, Type, UnitKind};
use support::*;

/// Byte offset of the `n`-th (0-based) occurrence of `needle` in `text`.
fn at(text: &str, needle: &str, n: usize) -> u32 {
    text.match_indices(needle).nth(n).expect(needle).0 as u32
}

fn target(out: &CheckOutput, file: u32, offset: u32) -> &Target {
    out.symbols
        .target_at(FileId(file), offset)
        .unwrap_or_else(|| panic!("nothing resolved at {offset}"))
        .1
}

#[test]
fn property_use_is_a_pack_property_with_percent_type() {
    let src = in_option("        stability += 5%");
    let out = run(&src);
    let off = at(&src, "stability", 0);
    match target(&out, 0, off) {
        Target::Pack(p) => {
            assert_eq!(p.kind, PackKind::Property);
            assert_eq!(p.march_name, "stability");
        }
        t => panic!("{t:?}"),
    }
    let (_, e) = out.symbols.expr_at(FileId(0), off + 1).unwrap();
    assert_eq!(e.ty, Type::Fixed(UnitKind::Percent));
    assert!(!e.constant);
    assert_eq!(e.scope.as_deref(), Some("Country"));
}

#[test]
fn event_declaration_has_its_generated_id_and_loc() {
    let src = in_option("        stability += 5%");
    let out = run(&src);
    let d = out.symbols.def_at(FileId(0), at(&src, "E for", 0)).unwrap();
    assert_eq!(d.kind, DefKind::Declaration("event".into()));
    assert_eq!(d.generated_ids.len(), 1);
    assert!(d.generated_ids[0].starts_with("m.") || d.generated_ids[0].contains('.'));
    assert!(d.loc.iter().any(|(_, t)| t == "T"), "{:?}", d.loc);
    // The keyword names the construct in the pack lib.
    match target(&out, 0, 1) {
        Target::Def(span) => {
            let c = out.symbols.def(*span).unwrap();
            assert_eq!(c.kind, DefKind::Construct);
        }
        t => panic!("{t:?}"),
    }
}

#[test]
fn call_in_one_module_resolves_to_function_in_another() {
    let a = "pub effect give(amount: Int) {\n    politicalPower += amount\n}\n";
    let b = "import util.{give}\n".to_owned() + &in_option("        give(5)");
    let out = check(&input(&[("util", a), ("main", &b)]));
    let off = at(&b, "give(5)", 0);
    let Target::Def(def) = target(&out, 1, off) else {
        panic!()
    };
    assert_eq!(def.file, FileId(0));
    assert_eq!(def.start, at(a, "give", 0));
    let d = out.symbols.def(*def).unwrap();
    assert_eq!(d.kind, DefKind::Function);
    assert_eq!(d.detail, "effect give(amount: Int)");
    assert_eq!(d.params[0].name, "amount");
    assert_eq!(d.generated_ids.len(), 1);
    // The parameter use in the body resolves to the parameter.
    let Target::Def(p) = target(&out, 0, at(a, "amount\n", 0)) else {
        panic!()
    };
    assert_eq!(p.start, at(a, "amount", 0));
    assert_eq!(out.symbols.def(*p).unwrap().kind, DefKind::Param);
    assert_eq!(
        out.symbols.def(*p).unwrap().ty,
        Some(Type::Int(UnitKind::None))
    );
}

#[test]
fn references_include_every_use() {
    let src = "effect a() {\n    politicalPower += 1\n}\n".to_owned()
        + &in_option("        a()\n        a()");
    let out = run(&src);
    let def = Span::new(FileId(0), at(&src, "a()", 0), at(&src, "a()", 0) + 1);
    assert_eq!(out.symbols.references(def).len(), 2);
}

#[test]
fn link_and_region_scopes() {
    let src = in_option("        capital.civilianFactories += 1");
    let out = run(&src);
    match target(&out, 0, at(&src, "capital", 0)) {
        Target::Pack(p) => assert_eq!(p.kind, PackKind::Link),
        t => panic!("{t:?}"),
    }
    match target(&out, 0, at(&src, "civilianFactories", 0)) {
        Target::Pack(p) => {
            assert_eq!(p.kind, PackKind::Property);
            assert_eq!(p.scope.as_deref(), Some("State"));
        }
        t => panic!("{t:?}"),
    }
    let r = out
        .symbols
        .region_at(FileId(0), at(&src, "capital", 0))
        .unwrap();
    assert_eq!(r.scope.as_deref(), Some("Country"));
    assert_eq!(r.mode, RegionMode::Effect);
}

#[test]
fn modifier_block_region() {
    let src = "spirit S {\n    name = \"S\"\n    modifiers {\n        \n    }\n}\n";
    let out = run(src);
    let r = out
        .symbols
        .region_at(FileId(0), at(src, "        \n", 0) + 4)
        .unwrap();
    assert_eq!(r.mode, RegionMode::Modifier);
}

#[test]
fn locals_and_pack_calls() {
    let src = in_option("        let n = 5\n        addPoliticalPower(n)");
    let out = run(&src);
    let Target::Def(d) = target(&out, 0, at(&src, "n)", 0)) else {
        panic!()
    };
    assert_eq!(d.start, at(&src, "n = 5", 0));
    let def = out.symbols.def(*d).unwrap();
    assert_eq!(def.kind, DefKind::Local { mutable: false });
    assert_eq!(def.value.as_deref(), Some("5"));
    match target(&out, 0, at(&src, "addPoliticalPower", 0)) {
        Target::Pack(p) => assert_eq!(p.kind, PackKind::Effect),
        t => panic!("{t:?}"),
    }
}

#[test]
fn class_declarations_collect_all_generated_ids() {
    let src = "class B(s: State) {\n    focus F {\n        name = \"F ${s.name}\"\n    }\n}\nfocusTree T for BEL {\n    B(State(6))\n    B(State(7))\n}\n";
    let out = run(src);
    let d = out.symbols.def_at(FileId(0), at(src, "F {", 0)).unwrap();
    assert_eq!(d.generated_ids.len(), 2, "{:?}", d.generated_ids);
    let Target::Def(p) = target(&out, 0, at(src, "s.name", 0)) else {
        panic!()
    };
    assert_eq!(p.start, at(src, "s: State", 0));
}

#[test]
fn broken_programs_still_record() {
    let src = in_option("        stability += 5%\n        nope(") + "\n";
    let (ast, parse_diags) = march_syntax::parse(FileId(0), &src);
    assert!(!parse_diags.is_empty());
    let mut inp = input(&[]);
    inp.files.push(march_sema::SourceInput {
        path: "src/main.march".into(),
        module: "main".into(),
        file: FileId(0),
        source: src.clone(),
        ast,
        origin: march_project::naming::NameOrigin::Own,
    });
    let out = check(&inp);

    assert!(
        out.symbols
            .target_at(FileId(0), at(&src, "stability", 0))
            .is_some()
    );
}
