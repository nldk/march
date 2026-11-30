//! `SemaSemantics` through the language server's `Semantics` seam.

use march_diagnostics::FileId;
use march_driver::GameSource;
use march_driver::lsp::SemaSemantics;
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use march_lsp::analysis::Origin;
use march_lsp::{ParsedFile, Semantics};
use std::fs;
use std::path::PathBuf;

const MOD_TOML: &str = "[mod]\nname = \"W\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

struct Doc {
    id: FileId,
    origin: Origin,
    path: PathBuf,
    text: String,
    ast: march_syntax::ast::SourceFile,
}

fn doc(id: u32, origin: Origin, path: PathBuf, text: &str) -> Doc {
    let (ast, _) = march_syntax::parse(FileId(id), text);
    Doc {
        id: FileId(id),
        origin,
        path,
        text: text.to_owned(),
        ast,
    }
}

fn pack_docs(pack: &Hoi4Pack, first: u32) -> Vec<Doc> {
    let mut paths: Vec<PathBuf> = fs::read_dir(pack.lib_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "march"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let text = fs::read_to_string(&p).unwrap();
            doc(first + i as u32, Origin::PackLib("hoi4"), p, &text)
        })
        .collect()
}

fn check(sema: &mut SemaSemantics, docs: &[Doc], pack: &Hoi4Pack) -> Vec<(FileId, &'static str)> {
    let parsed: Vec<ParsedFile> = docs
        .iter()
        .map(|d| ParsedFile {
            id: d.id,
            origin: &d.origin,
            path: &d.path,
            text: &d.text,
            ast: &d.ast,
        })
        .collect();
    sema.check(&parsed, Some(pack as &dyn GamePack))
        .into_iter()
        .map(|d| (d.primary.span.file, d.code))
        .collect()
}

#[test]
fn reports_checker_diagnostics_in_project_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::write(root.join("mod.toml"), MOD_TOML).unwrap();
    fs::create_dir_all(root.join("src/events")).unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let mut docs = vec![
        doc(
            0,
            Origin::Project(root.clone()),
            root.join("src/events/bad.march"),
            "import util\nevent U for Country {\n    title = \"U\"\n    option \"x\" { stability += 5\n        util.give() }\n}\n",
        ),
        doc(
            1,
            Origin::Project(root.clone()),
            root.join("src/util.march"),
            "pub effect give() {\n    politicalPower += 1\n}\n",
        ),
    ];
    docs.extend(pack_docs(&pack, 10));
    let mut sema = SemaSemantics::new(GameSource::Install(None));
    let diags = check(&mut sema, &docs, &pack);
    assert!(diags.contains(&(FileId(0), "E0303")), "{diags:?}");
    // `util` resolves as the module of src/util.march: no unknown name.
    assert!(!diags.iter().any(|(_, c)| *c == "E0201"), "{diags:?}");
}

#[test]
fn loose_file_is_checked_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let mut docs = vec![doc(
        0,
        Origin::Loose,
        tmp.path().join("loose.march"),
        "effect f() {\n    stability += 5\n}\n",
    )];
    docs.extend(pack_docs(&pack, 10));
    let mut sema = SemaSemantics::new(GameSource::Install(None));
    let diags = check(&mut sema, &docs, &pack);
    assert!(diags.contains(&(FileId(0), "E0303")), "{diags:?}");
}
