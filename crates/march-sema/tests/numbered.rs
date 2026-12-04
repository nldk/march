//! Numbered mod objects (contract 2 §5): declarations of a construct that
//! `adds object State numbered` become game states numbered after the
//! game's highest, gap-free, by their place in `march.ids.toml`.
mod support;

use march_diagnostics::FileId;
use march_gamepack::{GameData, GameObject};
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, CheckOutput, SourceInput};
use support::*;

const NUMBERED_LIB: &str = r#"
construct region {
    name ident
    adds object State numbered
    body: patch
    field name: String
    field owner: Country
    lower with hook "region"
}
"#;

fn lib() -> Vec<SourceInput> {
    let mut lib = pack_lib();
    lib.push(SourceInput {
        path: "lib/numbered.march".into(),
        module: "numbered".into(),
        file: FileId(98),
        source: NUMBERED_LIB.into(),
        ast: parse(FileId(98), NUMBERED_LIB),
        origin: NameOrigin::Library {
            name: "numbered".into(),
            compat: "1".into(),
        },
    });
    lib
}

/// Game data with countries BEL, HOL and states 1..=`last`.
fn game(last: u32) -> GameData {
    let mut g = game_data();
    let states = (1..=last)
        .map(|i| GameObject {
            id: i.to_string(),
            name: format!("State {i}"),
            props: [("owner".to_owned(), "BEL".to_owned())].into(),
        })
        .collect();
    g.objects.insert("State".into(), states);
    g
}

fn inp(files: &[(&str, &str)], game: GameData, ids: IdRegistry) -> CheckInput {
    let mut i = input(files);
    i.pack_lib = lib();
    i.game = game;
    i.ids = ids;
    i
}

fn numbers(out: &CheckOutput) -> Vec<(String, u32)> {
    out.numbered
        .iter()
        .map(|o| (o.key.clone(), o.number))
        .collect()
}

const TWO: &str = r#"
region Kempen { name = "Kempen" }
region NewLimburg { name = "New Limburg" }
"#;

#[test]
fn two_declarations_numbered_after_the_game() {
    let out = check(&inp(&[("map", TWO)], game(10), IdRegistry::default()));
    assert_clean(&out);
    assert_eq!(
        numbers(&out),
        [
            ("map::Kempen".to_owned(), 11),
            ("map::NewLimburg".to_owned(), 12)
        ]
    );
    assert_eq!(
        out.ids.numbered_keys("State"),
        ["map::Kempen", "map::NewLimburg"]
    );
    let ids: Vec<&str> = decls(&out)
        .iter()
        .filter(|d| d.construct == "region")
        .map(|d| d.generated_id.as_str())
        .collect();
    assert_eq!(ids, ["11", "12"]);
    assert!(out.numbered.iter().all(|o| !o.degraded));
}

#[test]
fn removing_one_moves_the_later_ones_down() {
    let first = check(&inp(&[("map", TWO)], game(10), IdRegistry::default()));
    let out = check(&inp(
        &[("map", "region NewLimburg { name = \"New Limburg\" }\n")],
        game(10),
        first.ids.clone(),
    ));
    assert_clean(&out);
    assert_eq!(numbers(&out), [("map::NewLimburg".to_owned(), 11)]);
    assert_eq!(out.ids.numbered_keys("State"), ["map::NewLimburg"]);
}

#[test]
fn a_variant_with_more_game_states_numbers_after_them() {
    // Review focus 3: the default build's game data ends at 10, a
    // variant's (with mods adding states) at 40: no gap in either.
    let out = check(&inp(&[("map", TWO)], game(40), IdRegistry::default()));
    assert_eq!(
        numbers(&out),
        [
            ("map::Kempen".to_owned(), 41),
            ("map::NewLimburg".to_owned(), 42)
        ]
    );
}

#[test]
fn the_name_and_the_number_are_states() {
    let src = r#"
region Kempen { name = "Kempen" }
setup BEL { capital = Kempen }
setup State(11) { manpower = 5 }
const K = Kempen.id
static assert(K == 11, "number")
static assert(len(states) == 11, "list")
"#;
    let out = check(&inp(&[("map", src)], game(10), IdRegistry::default()));
    assert_clean(&out);
    let setup = decls(&out)
        .into_iter()
        .find(|d| d.construct == "setup" && d.generated_id == "BEL")
        .expect("setup BEL");
    let capital = format!("{:?}", setup.fields["capital"].node);
    assert!(capital.contains("11"), "{capital}");
}

#[test]
fn another_module_names_it_without_import() {
    let out = check(&inp(
        &[
            ("map", "region Kempen { name = \"Kempen\" }\n"),
            ("countries", "setup BEL { capital = Kempen }\n"),
        ],
        game(10),
        IdRegistry::default(),
    ));
    assert_clean(&out);
}

#[test]
fn id_pin_is_not_allowed() {
    let out = check(&inp(
        &[("map", "@id(500)\nregion Kempen { name = \"Kempen\" }\n")],
        game(10),
        IdRegistry::default(),
    ));
    assert_code(&out, "E0704");
}

#[test]
fn renamed_from_keeps_the_number() {
    let first = check(&inp(&[("map", TWO)], game(10), IdRegistry::default()));
    let src = "@renamedFrom(Kempen)\nregion Campine { name = \"Kempen\" }\nregion NewLimburg { name = \"x\" }\n";
    let out = check(&inp(&[("map", src)], game(10), first.ids.clone()));
    assert_clean(&out);
    assert_eq!(
        numbers(&out),
        [
            ("map::Campine".to_owned(), 11),
            ("map::NewLimburg".to_owned(), 12)
        ]
    );
}

#[test]
fn inactive_declarations_are_not_numbered() {
    let src = "@if(mod(\"other\"))\nregion Kempen { name = \"Kempen\" }\nregion NewLimburg { name = \"x\" }\n";
    let out = check(&inp(&[("map", src)], game(10), IdRegistry::default()));
    assert_clean(&out);
    assert_eq!(numbers(&out), [("map::NewLimburg".to_owned(), 11)]);
}

#[test]
fn no_game_data_is_degraded_not_an_error() {
    let src = "region Kempen { name = \"Kempen\" }\nsetup State(6) { manpower = 5 }\nsetup BEL { capital = Kempen }\n";
    let out = check(&inp(
        &[("map", src)],
        GameData::default(),
        IdRegistry::default(),
    ));
    assert_clean(&out);
    assert_code(&out, "W0301");
    assert!(out.numbered[0].degraded);
}

#[test]
fn same_name_twice_is_an_error() {
    let src = "region Kempen { name = \"a\" }\nregion Kempen { name = \"b\" }\n";
    let out = check(&inp(&[("map", src)], game(10), IdRegistry::default()));
    assert!(!errors(&out).is_empty(), "{:#?}", out.diagnostics);
    assert_eq!(out.numbered.len(), 1);
}

/// A declaration inactive in this variant keeps its place in the list, so
/// building another variant does not reorder the numbers.
#[test]
fn inactive_declarations_keep_their_place() {
    let stored =
        IdRegistry::load("[numbered]\nState = [\"map::Kempen\", \"map::NewLimburg\"]\n").unwrap();
    let src = "@if(mod(\"other\"))\nregion Kempen { name = \"Kempen\" }\nregion NewLimburg { name = \"x\" }\n";
    let out = check(&inp(&[("map", src)], game(10), stored));
    assert_clean(&out);
    assert_eq!(numbers(&out), [("map::NewLimburg".to_owned(), 11)]);
    assert_eq!(
        out.ids.numbered_keys("State"),
        ["map::Kempen".to_owned(), "map::NewLimburg".to_owned()]
    );
    // Building the variant where both are active again: same order.
    let out = check(&inp(&[("map", src)], game(10), out.ids.clone()));
    assert_eq!(
        out.ids.numbered_keys("State"),
        ["map::Kempen".to_owned(), "map::NewLimburg".to_owned()]
    );
}
