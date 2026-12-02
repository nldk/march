//! `setup` (starting positions, packs/hoi4/lib/setup.march): the language
//! side — the grammar and schemas the checker accepts and the IR it makes.

mod common;

use march_diagnostics::{FileId, Severity};
use march_ir::ir::{EntryOp, IrArg, IrBlock, IrDecl};
use march_pdx::PdxValue;

/// Checks `src` (one file) against the bundled pack without game data;
/// returns the top-level declarations and every diagnostic.
fn check(src: &str) -> (Vec<IrDecl>, Vec<march_diagnostics::Diagnostic>) {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let (pack_lib, lib_diags) = march_sema::load_pack_lib(&pack, FileId(80));
    assert!(lib_diags.is_empty(), "{lib_diags:#?}");
    let (ast, syntax) = march_syntax::parse(FileId(0), src);
    assert!(syntax.is_empty(), "{syntax:#?}");
    let input = march_sema::CheckInput {
        mod_id: "m".into(),
        files: vec![march_sema::SourceInput {
            path: "src/main.march".into(),
            module: "main".into(),
            file: FileId(0),
            source: src.into(),
            ast,
            origin: march_project::naming::NameOrigin::Own,
        }],
        pack_lib,
        libraries: Vec::new(),
        variant: march_sema::Variant::default(),
        game: march_gamepack::GameData::default(),
        ids: march_project::ids::IdRegistry::default(),
        icons: Vec::new(),
    };
    let out = march_sema::check(&input, &pack);
    let decls = out
        .items
        .iter()
        .filter_map(|i| match i {
            march_codegen::Item::Decl { decl, .. } => Some(decl.clone()),
            _ => None,
        })
        .collect();
    (decls, out.diagnostics.clone())
}

fn errors(diags: &[march_diagnostics::Diagnostic]) -> Vec<&march_diagnostics::Diagnostic> {
    diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

fn ident(a: &IrArg) -> String {
    match a {
        IrArg::Const(PdxValue::Ident(s) | PdxValue::Str(s)) => s.clone(),
        IrArg::Const(PdxValue::Int(i)) => i.to_string(),
        IrArg::Const(PdxValue::Fixed(f)) => f.to_string(),
        other => format!("{other:?}"),
    }
}

/// (op, key, value) of an entries block.
fn entries(d: &IrDecl, block: &str) -> Vec<(EntryOp, String, Option<String>)> {
    match d.blocks.get(block) {
        Some(IrBlock::Entries(v)) => v
            .iter()
            .map(|e| (e.op, ident(&e.key), e.value.as_ref().map(ident)))
            .collect(),
        other => panic!("no entries block `{block}`: {other:?}"),
    }
}

fn child<'a>(d: &'a IrDecl, construct: &str) -> &'a IrDecl {
    d.children
        .iter()
        .find(|c| c.construct == construct)
        .unwrap_or_else(|| panic!("no `{construct}` in {:?}", d.children))
}

const COUNTRY: &str = r#"spirit WarEconomy for BEL {
    name = "War Economy"
}

flag ReworkActive for Country

setup BEL {
    capital = State(6)
    stability = 65%
    warSupport = 15%
    researchSlots = 3
    convoys = 40
    politics {
        ruling = democratic
        lastElection = 1932.11.27
        electionFrequency = 48
        electionsAllowed = true
        popularity { democratic = 60%; fascism = 15%; communism = 5%; neutrality = 20% }
    }
    leader = BEL_hubert_pierlot
    recruit += [BEL_paul_henri_spaak]
    spirits += [WarEconomy]
    spirits -= [BEL_language_barriers_ns]
    research += [infantry_weapons1]
    research -= [tech_support]
    diplomacy {
        guarantee += [NED, LUX]
        opinion { NED += 20 }
        faction { name = "Benelux"; members += [NED, LUX] }
    }
    flags += [ReworkActive]
    variables { neutrality_points = 10 }
    at 1939.1.1 { stability = 55% }
    withDlc "By Blood Alone" { research += [iw_small_airframe] }
    withoutDlc "By Blood Alone" { research += [early_fighter] }
}
"#;

#[test]
fn country_setup_checks_and_lowers_to_ir() {
    let (decls, diags) = check(COUNTRY);
    assert!(errors(&diags).is_empty(), "{diags:#?}");
    let setup = decls.iter().find(|d| d.construct == "setup").unwrap();
    assert_eq!(setup.generated_id, "BEL");
    assert_eq!(ident(&setup.fields["capital"].node), "6");
    assert_eq!(ident(&setup.fields["stability"].node), "0.65");
    assert_eq!(ident(&setup.fields["leader"].node), "BEL_hubert_pierlot");
    assert_eq!(
        entries(setup, "spirits"),
        vec![
            (EntryOp::Add, "m__WarEconomy".into(), None),
            (EntryOp::Sub, "BEL_language_barriers_ns".into(), None),
        ]
    );
    assert_eq!(
        entries(setup, "flags"),
        vec![(EntryOp::Add, "m__ReworkActive".into(), None)]
    );
    assert_eq!(
        entries(setup, "variables"),
        vec![(EntryOp::Set, "neutrality_points".into(), Some("10".into()))]
    );
    // No defaults in a patch body: what is not written keeps the game's.
    assert!(!setup.fields.contains_key("convoys") || ident(&setup.fields["convoys"].node) == "40");
    let politics = child(setup, "politics");
    assert_eq!(ident(&politics.fields["ruling"].node), "democratic");
    assert_eq!(ident(&politics.fields["lastElection"].node), "1932.11.27");
    assert_eq!(entries(politics, "popularity").len(), 4);
    let diplomacy = child(setup, "diplomacy");
    assert_eq!(
        entries(diplomacy, "opinion"),
        vec![(EntryOp::Add, "NED".into(), Some("20".into()))]
    );
    let faction = child(diplomacy, "faction");
    assert_eq!(entries(faction, "members").len(), 2);
    let at = child(setup, "at");
    assert_eq!(at.generated_id, "1939.1.1");
    assert_eq!(ident(&at.fields["stability"].node), "0.55");
    let with = child(setup, "withDlc");
    assert_eq!(with.generated_id, "By Blood Alone");
    assert_eq!(child(setup, "withoutDlc").generated_id, "By Blood Alone");
}

const STATE: &str = r#"setup State(6) {
    owner = NED
    controller = NED
    cores += [NED]; cores -= [BEL]
    claims += [GER]
    category = city
    manpower = 1200000
    buildings { infrastructure = 4; arms_factory = 2; air_base = 1 }
    provinceBuildings Province(6446) { bunker = 2; naval_base = 3 }
    victoryPoints { Province(6446) = 10 }
    resources { steel = 6 }
    at 1939.1.1 { owner = GER }
}
"#;

#[test]
fn state_setup_checks_and_lowers_to_ir() {
    let (decls, diags) = check(STATE);
    assert!(errors(&diags).is_empty(), "{diags:#?}");
    let setup = decls.iter().find(|d| d.construct == "setup").unwrap();
    assert_eq!(setup.generated_id, "6");
    assert_eq!(ident(&setup.fields["owner"].node), "NED");
    assert_eq!(
        entries(setup, "cores"),
        vec![
            (EntryOp::Add, "NED".into(), None),
            (EntryOp::Sub, "BEL".into(), None)
        ]
    );
    assert_eq!(
        entries(setup, "victoryPoints"),
        vec![(EntryOp::Set, "6446".into(), Some("10".into()))]
    );
    let pb = child(setup, "provinceBuildings");
    assert_eq!(pb.generated_id, "6446");
    assert_eq!(entries(pb, "body").len(), 2);
    assert_eq!(ident(&child(setup, "at").fields["owner"].node), "GER");
}

#[test]
fn state_fields_are_not_country_fields() {
    let (_, diags) = check("setup State(6) { stability = 50% }\nsetup BEL { owner = NED }\n");
    let errs = errors(&diags);
    assert_eq!(errs.len(), 2, "{diags:#?}");
    assert!(errs.iter().all(|d| d.code == "E0606"), "{errs:#?}");
}

#[test]
fn plus_equals_needs_a_list_field() {
    let (_, diags) = check("setup BEL { stability += 5% }\n");
    let errs = errors(&diags);
    assert_eq!(errs.len(), 1, "{diags:#?}");
    assert!(
        errs[0].message.contains("list items"),
        "{}",
        errs[0].message
    );
}

#[test]
fn bad_date_is_e0613() {
    let (_, diags) = check("setup BEL { at 1939.13.1 { stability = 50% } }\n");
    assert!(diags.iter().any(|d| d.code == "E0613"), "{diags:#?}");
}

#[test]
fn duplicate_setup_names_both_places() {
    let src = "setup BEL { stability = 50% }\nsetup BEL { warSupport = 10% }\n";
    let (_, diags) = check(src);
    let dup: Vec<_> = diags.iter().filter(|d| d.code == "E0612").collect();
    assert_eq!(dup.len(), 1, "{diags:#?}");
    // The second one is reported, with a label at the first.
    assert_eq!(dup[0].primary.span.start, src.rfind("BEL").unwrap() as u32);
    assert_eq!(dup[0].secondary.len(), 1);
    assert_eq!(
        dup[0].secondary[0].span.start,
        src.find("BEL").unwrap() as u32
    );
}
