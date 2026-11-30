//! Translations (spec §10): `loc/translations.csv` in the build and the
//! `march loc` export / import / report operations.

mod common;

use common::*;
use march_assets::loc_csv::{LocRow, LocTable, Translation, read_csv, write_csv};
use march_build::BuildError;
use march_build::build::{BuildMode, BuildReport, build};
use march_build::loc::{TRANSLATIONS_FILE, export, import, report};
use march_build::project::Project;
use march_build::variant::{VariantSpec, resolve_variant};
use march_diagnostics::FileId;
use march_pdx::LocFile;
use std::fs;
use std::path::Path;

fn source() -> LocFile {
    LocFile {
        language: "english".into(),
        entries: vec![
            ("widgets.1.title".into(), "Hello".into()),
            ("widgets.1.desc".into(), "World".into()),
        ],
    }
}

fn compiler() -> FakeCompiler {
    FakeCompiler {
        loc: Some(source()),
        ..FakeCompiler::default()
    }
}

const LANGS: &str = "\n[localisation]\nlanguages = [\"french\"]\n";

fn loc_project(root: &Path) -> Project {
    write(root, "mod.toml", &format!("{MOD_TOML}{LANGS}"));
    write(root, "src/main.march", "x");
    load(root)
}

fn table(french_title: Option<&str>) -> LocTable {
    LocTable {
        default_language: "english".into(),
        languages: vec!["french".into()],
        rows: vec![LocRow {
            key: "widgets.1.title".into(),
            source: "Hello".into(),
            translations: french_title
                .map(|t| {
                    [(
                        "french".to_owned(),
                        Translation {
                            text: t.into(),
                            source_hash: None,
                        },
                    )]
                    .into()
                })
                .unwrap_or_default(),
        }],
    }
}

fn run(p: &Project, mode: BuildMode) -> BuildReport {
    let v = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    build(p, &v, &FakePack::default(), &compiler(), mode).unwrap()
}

#[test]
fn build_writes_one_loc_file_per_translated_language() {
    let tmp = tempfile::tempdir().unwrap();
    write_bytes(
        tmp.path(),
        TRANSLATIONS_FILE,
        &write_csv(&table(Some("Bonjour"))),
    );
    let p = loc_project(tmp.path());
    let report = run(&p, BuildMode::Write);
    assert!(report.written, "{:?}", report.diagnostics);
    assert_eq!(report.loc, Some(source()));
    let bytes = fs::read(
        tmp.path()
            .join("target/default/widgets/loc/french/widgets.yml"),
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "\u{feff}l_french:\n widgets.1.title:0 \"Bonjour\"\n widgets.1.desc:0 \"World\"\n",
        "untranslated texts fall back to the source text"
    );
}

#[test]
fn without_a_translation_table_nothing_extra_is_written() {
    let tmp = tempfile::tempdir().unwrap();
    let p = loc_project(tmp.path());
    let report = run(&p, BuildMode::Write);
    assert!(report.written);
    assert!(!tmp.path().join("target/default/widgets/loc").exists());
}

#[test]
fn a_malformed_translation_table_stops_the_build() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), TRANSLATIONS_FILE, "not,a,translation,table\n");
    let p = loc_project(tmp.path());
    let report = run(&p, BuildMode::Write);
    assert!(!report.written);
    let e = report
        .diagnostics
        .iter()
        .find(|d| d.code == "E1005")
        .expect("E1005");
    let file = p.sources.get(e.primary.span.file).unwrap();
    assert_eq!(file.display, TRANSLATIONS_FILE);
}

fn read_table(path: &Path) -> LocTable {
    let (t, diags) = read_csv(&fs::read(path).unwrap(), FileId(0));
    assert!(diags.is_empty(), "{diags:?}");
    t
}

#[test]
fn export_writes_the_table_with_the_manifest_languages() {
    let tmp = tempfile::tempdir().unwrap();
    let p = loc_project(tmp.path());
    let outcome = export(&p, &source(), None).unwrap();
    let path = tmp.path().join(TRANSLATIONS_FILE);
    assert_eq!(outcome.path, path);
    let t = read_table(&path);
    assert_eq!(t.default_language, "english");
    assert_eq!(t.languages, ["french"]);
    assert_eq!(t.rows.len(), 2);
    assert!(t.rows[0].translations.is_empty());

    let elsewhere = tmp.path().join("for-translators.csv");
    let outcome = export(&p, &source(), Some(&elsewhere)).unwrap();
    assert_eq!(outcome.path, elsewhere);
    assert_eq!(read_table(&elsewhere).rows.len(), 2);
}

#[test]
fn import_merges_into_the_table_and_report_sees_it() {
    let tmp = tempfile::tempdir().unwrap();
    let p = loc_project(tmp.path());
    export(&p, &source(), None).unwrap();
    let before = report(&p, &source()).unwrap();
    let french = &before.report.as_ref().unwrap().languages[0];
    assert_eq!((french.translated, french.total), (0, 2));
    assert!(before.diagnostics.iter().any(|d| d.code == "W1003"));

    let returned = tmp.path().join("returned.csv");
    fs::write(&returned, write_csv(&table(Some("Bonjour")))).unwrap();
    let p = load(tmp.path());
    let outcome = import(&p, &returned).unwrap();
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    let t = read_table(&tmp.path().join(TRANSLATIONS_FILE));
    assert_eq!(
        t.row("widgets.1.title").unwrap().translations["french"].text,
        "Bonjour"
    );

    let p = load(tmp.path());
    let after = report(&p, &source()).unwrap();
    let french = &after.report.as_ref().unwrap().languages[0];
    assert_eq!(
        (french.translated, french.missing.clone()),
        (1, vec!["widgets.1.desc".to_owned()])
    );
}

#[test]
fn import_of_a_malformed_file_points_at_it_and_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let p = loc_project(tmp.path());
    let bad = tmp.path().join("bad.csv");
    fs::write(&bad, "nope\n").unwrap();
    let Err(BuildError::Diagnostics {
        sources,
        diagnostics,
    }) = import(&p, &bad)
    else {
        panic!("expected diagnostics")
    };
    assert_eq!(diagnostics[0].code, "E1005");
    let file = sources.get(diagnostics[0].primary.span.file).unwrap();
    assert_eq!(file.path, bad);
    assert!(!tmp.path().join(TRANSLATIONS_FILE).exists());
}

#[test]
fn source_from_a_localisation_file() {
    use march_build::loc::read_source;
    let tmp = tempfile::tempdir().unwrap();
    let p = loc_project(tmp.path());
    let good = tmp.path().join("en.yml");
    fs::write(&good, "\u{feff}l_english:\n a:0 \"A\"\n b: \"B\"\n").unwrap();
    let loc = read_source(&p, &good).unwrap();
    assert_eq!(loc.language, "english");
    assert_eq!(
        loc.entries,
        [("a".into(), "A".into()), ("b".into(), "B".into())]
    );

    let headless = tmp.path().join("bad.yml");
    fs::write(&headless, " a:0 \"A\"\n").unwrap();
    let Err(BuildError::Diagnostics {
        diagnostics,
        sources,
    }) = read_source(&p, &headless)
    else {
        panic!("expected diagnostics")
    };
    assert!(
        diagnostics.iter().all(|d| d.code == "E1305"),
        "{diagnostics:?}"
    );
    assert_eq!(
        sources.get(diagnostics[0].primary.span.file).unwrap().path,
        headless
    );
}
