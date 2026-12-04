//! Studio part 5, the language: `state Kempen { … }` (a new state, a
//! State by name), `province Province(n) { terrain = … }` and
//! `provinces += / -=` in `setup State(n)`.

use march_diagnostics::{Diagnostic, FileId, Severity};
use march_gamepack::{GameData, GameObject};
use march_ir::ir::IrDecl;

fn obj(id: &str, props: &[(&str, &str)]) -> GameObject {
    GameObject {
        id: id.into(),
        name: id.into(),
        props: props
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

/// Countries BEL and NED, states 1..=10 (6 holds 6446 and 6560, 7 holds
/// 11506 and the lake 9999), terrain and state categories.
pub fn game() -> GameData {
    let mut g = GameData {
        version: Some("1.99".into()),
        ..GameData::default()
    };
    let o = &mut g.objects;
    o.insert(
        "Country".into(),
        vec![obj("BEL", &[]), obj("NED", &[]), obj("GER", &[])],
    );
    o.insert(
        "State".into(),
        (1..=10)
            .map(|i| obj(&i.to_string(), &[("owner", "BEL")]))
            .collect(),
    );
    o.insert(
        "Province".into(),
        vec![
            obj("6446", &[("state", "6")]),
            obj("6560", &[("state", "6")]),
            obj("11506", &[("state", "7")]),
            obj("9999", &[("state", "7"), ("lake", "yes")]),
        ],
    );
    o.insert(
        "Terrain".into(),
        ["plains", "forest", "hills", "lakes"]
            .iter()
            .map(|t| obj(t, &[]))
            .collect(),
    );
    o.insert(
        "StateCategory".into(),
        vec![obj("rural", &[]), obj("city", &[])],
    );
    o.insert(
        "Building".into(),
        vec![obj("infrastructure", &[]), obj("naval_base", &[])],
    );
    o.insert("Resource".into(), vec![obj("steel", &[])]);
    g
}

/// Checks the files (`(module, text)`) with the bundled pack and `game`.
pub fn check(files: &[(&str, &str)], game: GameData) -> (Vec<IrDecl>, Vec<Diagnostic>) {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let (pack_lib, lib_diags) = march_sema::load_pack_lib(&pack, FileId(80));
    assert!(lib_diags.is_empty(), "{lib_diags:#?}");
    let files = files
        .iter()
        .enumerate()
        .map(|(i, (module, src))| {
            let (ast, syntax) = march_syntax::parse(FileId(i as u32), src);
            assert!(syntax.is_empty(), "{syntax:#?}");
            march_sema::SourceInput {
                path: format!("src/{module}.march"),
                module: (*module).into(),
                file: FileId(i as u32),
                source: (*src).into(),
                ast,
                origin: march_project::naming::NameOrigin::Own,
            }
        })
        .collect();
    let input = march_sema::CheckInput {
        mod_id: "m".into(),
        files,
        pack_lib,
        libraries: Vec::new(),
        variant: march_sema::Variant::default(),
        game,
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

fn errors(diags: &[Diagnostic]) -> Vec<&Diagnostic> {
    diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

#[track_caller]
fn clean(diags: &[Diagnostic]) {
    assert!(errors(diags).is_empty(), "{diags:#?}");
}

const KEMPEN: &str = r#"
state Kempen {
    name = "Kempen"
    provinces = [Province(6446), Province(11506)]
    category = rural
    manpower = 120000
    owner = BEL
    cores += [BEL]
    buildings { infrastructure = 3 }
    victoryPoints { Province(6446) = 5 }
    provinceBuildings Province(6446) { naval_base = 1 }
    at 1939.1.1 { owner = GER }
}
"#;

#[test]
fn state_declaration_checks() {
    let (decls, diags) = check(&[("map", KEMPEN)], game());
    clean(&diags);
    let kempen = decls.iter().find(|d| d.construct == "state").unwrap();
    assert_eq!(kempen.generated_id, "11");
    assert!(kempen.fields.contains_key("category"));
}

#[test]
fn state_used_as_capital_and_argument() {
    let src = format!(
        "{KEMPEN}
setup BEL {{ capital = Kempen }}
effect claimIt() {{
    if (BEL.capital == Kempen) {{ Kempen.addCoreOf(NED) }}
}}
event E for Country BEL {{
    title = \"t\"
    option \"o\" {{ claimIt() }}
}}
"
    );
    let (_, diags) = check(&[("map", &src)], game());
    clean(&diags);
}

#[test]
fn setup_provinces_plus_minus() {
    let src = "setup State(6) {\n    provinces += [Province(11506)]\n    provinces -= [Province(6560)]\n}\n";
    let (decls, diags) = check(&[("map", src)], game());
    clean(&diags);
    let setup = &decls[0];
    let Some(march_ir::ir::IrBlock::Entries(entries)) = setup.blocks.get("provinces") else {
        panic!("{setup:#?}")
    };
    assert_eq!(entries.len(), 2);
}

#[test]
fn setup_provinces_assign_is_e1397() {
    // The checker accepts it as a field; the setup hook refuses it when
    // lowering.
    let src = "setup State(6) {\n    provinces = [Province(11506)]\n}\n";
    let (decls, diags) = check(&[("map", src)], game());
    clean(&diags);
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let hook = march_gamepack::GamePack::hook(&pack, "setup").expect("setup hook");
    let input = march_ir::LoweringInput {
        decl: decls[0].clone(),
        loc: Vec::new(),
        mod_id: "m".into(),
        build: Default::default(),
    };
    let err = hook.lower(&input).unwrap_err();
    assert_eq!(err[0].code, "E1397", "{err:#?}");
}

#[test]
fn province_terrain_unknown_is_error() {
    let (_, diags) = check(
        &[("map", "province Province(6446) { terrain = forest }\n")],
        game(),
    );
    clean(&diags);
    let (_, diags) = check(
        &[("map", "province Province(6446) { terrain = lava }\n")],
        game(),
    );
    assert!(!errors(&diags).is_empty(), "{diags:#?}");
}

#[test]
fn lake_province_is_a_province() {
    let src = "setup State(6) {\n    provinces += [Province(9999)]\n}\n";
    let (_, diags) = check(&[("map", src)], game());
    clean(&diags);
}

#[test]
fn state_variable_still_parses() {
    // Review focus 5: `state` the construct keyword and `state` the name.
    let src = format!(
        "{KEMPEN}
on stateControlChanged {{
    if (state.isCoastal) {{ state.addCoreOf(BEL) }}
}}
effect f() {{
    let state = BEL.capital
    state.addCoreOf(NED)
}}
event E for Country BEL {{
    title = \"t\"
    option \"o\" {{ f() }}
}}
"
    );
    let (_, diags) = check(&[("map", &src)], game());
    clean(&diags);
}

/// Review focus 3 with the build's own lookup: a variant whose mod adds
/// states 11 and 12 numbers the first new state 13; without the mod, 11.
#[test]
fn a_variant_mod_adds_states_numbered_after_them() {
    let dir = std::env::temp_dir().join(format!("march-states-variant-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (install, m) = (dir.join("game"), dir.join("bigger_map"));
    std::fs::create_dir_all(install.join("history/states")).unwrap();
    std::fs::create_dir_all(m.join("history/states")).unwrap();
    for id in [11, 12] {
        std::fs::write(
            m.join(format!("history/states/{id}-New.txt")),
            format!("state = {{ id = {id} name = \"STATE_{id}\" provinces = {{ }} }}\n"),
        )
        .unwrap();
    }
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let mut with_mod = game();
    march_gamepack::GamePack::add_mod_objects(
        &pack,
        &mut with_mod,
        &march_ir::GameFiles::new(Some(install.clone()), vec![m]),
    );
    let (decls, diags) = check(&[("map", KEMPEN)], with_mod);
    clean(&diags);
    assert_eq!(
        decls
            .iter()
            .find(|d| d.construct == "state")
            .unwrap()
            .generated_id,
        "13"
    );
    let mut without = game();
    march_gamepack::GamePack::add_mod_objects(
        &pack,
        &mut without,
        &march_ir::GameFiles::new(Some(install), Vec::new()),
    );
    let (decls, _) = check(&[("map", KEMPEN)], without);
    assert_eq!(
        decls
            .iter()
            .find(|d| d.construct == "state")
            .unwrap()
            .generated_id,
        "11"
    );
}

/// A compile-time loop over `states` reads a new state's own plain values
/// (`owner`) like a game state's.
#[test]
fn new_state_in_compile_time_loop_has_its_owner() {
    let src = format!(
        "{KEMPEN}
event E for Country BEL {{
    title = \"t\"
    option \"o\" {{ for (s in states where (s.owner == BEL)) {{ s.addCoreOf(NED) }} }}
}}
"
    );
    let (_, diags) = check(&[("map", &src)], game());
    clean(&diags);
}

/// Compile-time reads see the mod's layout: a province's `state` is the
/// state it ends in (a new state, or a game state it moved into), and a
/// state's `coastal` follows its provinces.
#[test]
fn compile_time_reads_see_the_mods_layout() {
    let mut game = game();
    for p in game.objects.get_mut("Province").unwrap() {
        let coastal = if p.id == "6446" { "yes" } else { "no" };
        p.props.insert("coastal".into(), coastal.into());
    }
    let src = format!(
        "{KEMPEN}
setup State(7) {{ provinces += [Province(6560)] }}
static assert(Province(6446).state.id == 11)
static assert(Province(6446).state == Kempen)
static assert(Province(6560).state.id == 7)
static assert(Province(9999).state.id == 7)
static assert(Kempen.coastal)
"
    );
    let (_, diags) = check(&[("map", &src)], game);
    clean(&diags);
}

/// Without layout changes the game's data is read as it is.
#[test]
fn compile_time_reads_without_changes_see_the_game() {
    let src = "static assert(Province(6446).state.id == 6)\n";
    let (_, diags) = check(&[("map", src)], game());
    clean(&diags);
}
