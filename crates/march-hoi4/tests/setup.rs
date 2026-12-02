//! `setup` (starting positions, packs/hoi4/lib/setup.march): the language
//! side — the grammar and schemas the checker accepts and the IR it makes.

mod common;

use march_diagnostics::{FileId, Severity};
use march_ir::ir::{EntryOp, IrArg, IrBlock, IrDecl, PatchTarget};
use march_pdx::PdxValue;
use march_pdx::patch::PatchOp;

thread_local! {
    /// The checker's localisation of the last `check` on this thread.
    static LAST_LOC: std::cell::RefCell<Vec<march_ir::ir::IrLoc>> = const { std::cell::RefCell::new(Vec::new()) };
}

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
    LAST_LOC.with(|l| {
        *l.borrow_mut() = out
            .items
            .iter()
            .flat_map(|i| match i {
                march_codegen::Item::Decl { loc, .. } => loc.clone(),
                _ => Vec::new(),
            })
            .collect();
    });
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

fn lower(decl: &IrDecl) -> march_ir::LoweringOutput {
    let input = march_ir::LoweringInput {
        decl: decl.clone(),
        loc: LAST_LOC.with(|l| l.borrow().clone()),
        mod_id: "m".into(),
        build: Default::default(),
    };
    common::lower("setup", &input).expect("lowers")
}

fn ops(out: &march_ir::LoweringOutput) -> Vec<String> {
    out.patches[0]
        .steps
        .iter()
        .map(|s| match &s.op {
            PatchOp::Raw(nodes) => format!("raw {}", march_pdx::write_script(nodes).trim()),
            PatchOp::AppendDateBlock { date, nodes } => {
                format!("at {date} {}", march_pdx::write_script(nodes).trim())
            }
            op => format!("{op:?} carry={:?}", s.carry),
        })
        .collect()
}

#[test]
fn country_setup_patch_steps() {
    let (decls, diags) = check(COUNTRY);
    assert!(errors(&diags).is_empty(), "{diags:#?}");
    let setup = decls.iter().find(|d| d.construct == "setup").unwrap();
    let out = lower(setup);
    assert_eq!(out.patches.len(), 1);
    assert_eq!(out.patches[0].target, PatchTarget::Country("BEL".into()));
    let ops = ops(&out);
    let has = |want: &str| {
        assert!(
            ops.iter().any(|o| o.contains(want)),
            "no `{want}` in {ops:#?}"
        );
    };
    has(r#"Set { path: ["set_stability"], value: Fixed(Fixed(650)) } carry=[["set_stability"]]"#);
    has(r#"Set { path: ["capital"], value: Ident("6") }"#);
    has(r#"AddItem { path: ["add_ideas"], item: Ident("m__WarEconomy") }"#);
    has(r#"RemoveItem { path: ["add_ideas"], item: Ident("BEL_language_barriers_ns") }"#);
    has(r#"RemoveItem { path: ["set_technology"], item: Ident("tech_support") }"#);
    has("raw set_technology = {\n\tinfantry_weapons1 = 1\n}");
    has(
        r#"Set { path: ["set_politics", "ruling_party"], value: Ident("democratic") } carry=[["set_politics", "ruling_party"]]"#,
    );
    has(
        r#"Set { path: ["set_popularities", "democratic"], value: Int(60) } carry=[["set_popularities"]]"#,
    );
    has(r#"Set { path: ["promote_character"], value: Ident("BEL_hubert_pierlot") }"#);
    has(r#"AddItem { path: ["give_guarantee"], item: Ident("NED") }"#);
    has("raw add_opinion_modifier = {\n\ttarget = NED\n\tmodifier = m_setup_BEL_NED\n}");
    has(
        "raw create_faction_from_template = {\n\ttemplate = faction_template_generic\n\tname = m_setup_BEL_faction\n}\nadd_to_faction = NED\nadd_to_faction = LUX",
    );
    has("raw set_variable = {\n\tneutrality_points = 10\n}");
    has("at 1939.1.1 set_stability = 0.55");
    has(
        "raw if = {\n\tlimit = {\n\t\thas_dlc = \"By Blood Alone\"\n\t}\n\tset_technology = {\n\t\tiw_small_airframe = 1\n\t}\n}",
    );
    has("NOT = {\n\t\t\thas_dlc = \"By Blood Alone\"");
    // The `at` block carries its own sets forward from its date.
    let at = out.patches[0]
        .steps
        .iter()
        .find(|s| matches!(s.op, PatchOp::AppendDateBlock { .. }))
        .unwrap();
    assert_eq!(at.carry, vec![vec!["set_stability".to_owned()]]);
    assert_eq!(at.carry_from.as_deref(), Some("1939.1.1"));
    // The opinion modifier and the faction's name.
    assert_eq!(
        out.files[0].path,
        "common/opinion_modifiers/m_setup_opinions.txt"
    );
    assert_eq!(
        march_pdx::write_script(&out.files[0].nodes),
        "opinion_modifiers = {\n\tm_setup_BEL_NED = {\n\t\tvalue = 20\n\t}\n}\n"
    );
    assert_eq!(out.loc[0].key, "m_setup_BEL_faction");
    assert_eq!(out.loc[0].text, "Benelux");
}

#[test]
fn junior_side_links_are_effects_of_the_other_country() {
    let src = "setup BEL {\n    diplomacy { overlord = FRA; autonomy = autonomy_dominion; joinFaction = ENG }\n}\n";
    let (decls, diags) = check(src);
    assert!(errors(&diags).is_empty(), "{diags:#?}");
    let out = lower(&decls[0]);
    let ops = ops(&out);
    assert!(ops.contains(&"raw FRA = {\n\tset_autonomy = {\n\t\ttarget = BEL\n\t\tautonomous_state = autonomy_dominion\n\t}\n}".to_owned()), "{ops:#?}");
    assert!(
        ops.contains(&"raw ENG = {\n\tadd_to_faction = BEL\n}".to_owned()),
        "{ops:#?}"
    );
}

#[test]
fn state_setup_patch_steps() {
    let (decls, diags) = check(STATE);
    assert!(errors(&diags).is_empty(), "{diags:#?}");
    let out = lower(&decls[0]);
    assert_eq!(out.patches[0].target, PatchTarget::State(6));
    let steps = &out.patches[0].steps;
    let history = vec!["state".to_owned(), "history".to_owned()];
    let owner = steps
        .iter()
        .find(|s| matches!(&s.op, PatchOp::Set { path, .. } if path == &["owner"]))
        .unwrap();
    assert_eq!(owner.within, history);
    let manpower = steps
        .iter()
        .find(|s| matches!(&s.op, PatchOp::Set { path, .. } if path == &["manpower"]))
        .unwrap();
    assert_eq!(manpower.within, vec!["state".to_owned()]);
    let ops = ops(&out);
    let has = |want: &str| {
        assert!(
            ops.iter().any(|o| o.contains(want)),
            "no `{want}` in {ops:#?}"
        );
    };
    has(r#"Set { path: ["controller"], value: Ident("NED") }"#);
    has(r#"AddItem { path: ["add_core_of"], item: Ident("NED") }"#);
    has(r#"RemoveItem { path: ["add_core_of"], item: Ident("BEL") }"#);
    has(r#"Set { path: ["buildings", "arms_factory"], value: Int(2) }"#);
    has(r#"Set { path: ["buildings", "6446", "naval_base"], value: Int(3) }"#);
    has(r#"Set { path: ["resources", "steel"], value: Int(6) }"#);
    has("raw victory_points = {\n\t6446\n\t10\n}");
    has("at 1939.1.1 owner = GER\ncontroller = GER");
}

#[test]
fn state_only_fields_cannot_be_dated() {
    let (decls, diags) = check("setup State(6) { at 1939.1.1 { manpower = 5 } }\n");
    assert!(errors(&diags).is_empty(), "{diags:#?}");
    let input = march_ir::LoweringInput {
        decl: decls[0].clone(),
        loc: Vec::new(),
        mod_id: "m".into(),
        build: Default::default(),
    };
    let errs = common::lower("setup", &input).unwrap_err();
    assert_eq!(errs[0].code, "E1322");
}

/// A spirit of the mod declared in another file and not imported: the
/// error says where it is and how to import it (found building the
/// showcase with a setup in its own file).
#[test]
fn spirit_from_another_file_needs_an_import() {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let (pack_lib, _) = march_sema::load_pack_lib(&pack, FileId(80));
    let file = |id: u32, module: &str, src: &str| {
        let (ast, syntax) = march_syntax::parse(FileId(id), src);
        assert!(syntax.is_empty(), "{syntax:#?}");
        march_sema::SourceInput {
            path: format!("src/{module}.march"),
            module: module.into(),
            file: FileId(id),
            source: src.into(),
            ast,
            origin: march_project::naming::NameOrigin::Own,
        }
    };
    let mut game = march_gamepack::GameData::default();
    game.objects.insert(
        "Idea".into(),
        vec![march_gamepack::GameObject {
            id: "BEL_neutrality".into(),
            name: "Neutrality".into(),
            props: Default::default(),
        }],
    );
    let check = |setup: &str| {
        let input = march_sema::CheckInput {
            mod_id: "m".into(),
            files: vec![
                file(0, "setup", setup),
                file(
                    1,
                    "spirits",
                    "pub spirit Recovery for BEL {\n    name = \"Recovery\"\n}\n",
                ),
            ],
            pack_lib: pack_lib.clone(),
            libraries: Vec::new(),
            variant: march_sema::Variant::default(),
            game: game.clone(),
            ids: march_project::ids::IdRegistry::default(),
            icons: Vec::new(),
        };
        march_sema::check(&input, &pack).diagnostics.clone()
    };
    let diags = check("setup BEL { spirits += [Recovery] }\n");
    let e = diags.iter().find(|d| d.code == "E0201").expect("E0201");
    assert_eq!(
        e.help.as_deref(),
        Some("`Recovery` is declared in `spirits`: add `import spirits.{Recovery}`")
    );
    let diags = check("import spirits.{Recovery}\n\nsetup BEL { spirits += [Recovery] }\n");
    assert!(errors(&diags).is_empty(), "{diags:#?}");
}
