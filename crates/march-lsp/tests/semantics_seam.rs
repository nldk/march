//! The `Semantics` seam the type checker plugs into, exercised with a fake.
mod common;

use common::*;
use lsp_types::{NumberOrString, Position};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::GamePack;
use march_lsp::analysis::Origin;
use march_lsp::{Config, ParsedFile, Semantics};

/// Reports W9999 at the start of every file while any file contains
/// `BREAK`; says every position is in `State` scope; resolves every name
/// to the first byte of the first file.
struct Fake {
    first: Option<FileId>,
}

impl Semantics for Fake {
    fn check(&mut self, files: &[ParsedFile<'_>], pack: Option<&dyn GamePack>) -> Vec<Diagnostic> {
        assert!(pack.is_some(), "the checker gets the game pack");
        assert!(
            files.iter().any(|f| matches!(f.origin, Origin::PackLib(_))),
            "and the pack's construct declarations"
        );
        self.first = files.iter().map(|f| f.id).min();
        if !files.iter().any(|f| f.text.contains("BREAK")) {
            return Vec::new();
        }
        files
            .iter()
            .map(|f| Diagnostic::warning("W9999", "broken elsewhere", Span::new(f.id, 0, 1)))
            .collect()
    }

    fn definition(&self, _file: FileId, _offset: u32) -> Option<Span> {
        self.first.map(|f| Span::new(f, 0, 1))
    }

    fn scope_at(&self, _file: FileId, _offset: u32) -> Option<String> {
        Some("State".into())
    }

    fn hover(&self, _file: FileId, _offset: u32) -> Option<String> {
        Some("type: `Int`".into())
    }
}

fn config() -> Config {
    Config {
        semantics: || Box::new(Fake { first: None }),
        ..Config::new(HOI4)
    }
}

#[test]
fn semantic_diagnostics_are_republished_when_another_file_changes() {
    let tmp = project("hoi4", &[]);
    let root = tmp.path().canonicalize().unwrap();
    let a = uri(&root.join("src/a.march"));
    let b = uri(&root.join("src/b.march"));
    let elsewhere = tempfile::tempdir().unwrap();
    let loose = uri(&elsewhere.path().join("loose.march"));
    let mut c = Client::start_with(config());
    c.open(&loose, "effect l() {}\n");
    assert!(c.wait_diagnostics(&loose).diagnostics.is_empty());
    c.open(&a, "effect a() {}\n");
    assert!(c.wait_diagnostics(&a).diagnostics.is_empty());
    c.open(&b, "effect b() {}\n");
    assert!(c.wait_diagnostics(&b).diagnostics.is_empty());
    c.change(&b, 2, "effect b() {}\n// BREAK\n");
    // `a` is republished after every change; wait for the one after BREAK.
    let diags = loop {
        let d = c.wait_diagnostics(&a).diagnostics;
        if !d.is_empty() {
            break d;
        }
    };
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].code, Some(NumberOrString::String("W9999".into())));
    // A file outside the project is checked on its own: the change in the
    // project does not touch it (nothing new, or nothing wrong, published).
    assert!(
        c.wait_diagnostics_now(&loose).is_empty(),
        "a file outside the project is checked on its own"
    );
    c.shutdown();
}

#[test]
fn completion_is_filtered_by_the_scope_the_checker_reports() {
    let tmp = tempfile::tempdir().unwrap();
    let a = uri(&tmp.path().join("a.march"));
    let mut c = Client::start_with(config());
    c.open(&a, "effect a() {\n    \n}\n");
    let labels = completion_labels(&mut c, &a, 1, 4);
    assert!(
        labels.iter().any(|l| l == "addBuildingConstruction"),
        "{labels:?}"
    );
    assert!(!labels.iter().any(|l| l == "politicalPower"), "{labels:?}");
    assert!(
        !labels.iter().any(|l| l == "addPoliticalPower"),
        "{labels:?}"
    );
    c.shutdown();
}

#[test]
fn checker_definition_and_hover_win() {
    let tmp = tempfile::tempdir().unwrap();
    let a = uri(&tmp.path().join("a.march"));
    let mut c = Client::start_with(config());
    c.open(&a, "effect a() {\n    addPoliticalPower(1)\n}\n");
    c.wait_diagnostics(&a);
    let locs = definition(&mut c, &a, 1, 6);
    assert_eq!(locs.len(), 1);
    assert_eq!(locs[0].range.start, Position::new(0, 0));
    let hover = c
        .request::<lsp_types::request::HoverRequest>(lsp_types::HoverParams {
            text_document_position_params: doc_pos(&a, 1, 6),
            work_done_progress_params: Default::default(),
        })
        .unwrap();
    let lsp_types::HoverContents::Markup(m) = hover.contents else {
        panic!()
    };
    assert!(m.value.starts_with("type: `Int`"), "{}", m.value);
    assert!(m.value.contains("Add political power"), "{}", m.value);
    c.shutdown();
}

/// No diagnostics; the game has two technologies.
struct WithTechnologies;

impl Semantics for WithTechnologies {
    fn check(&mut self, _: &[ParsedFile<'_>], _: Option<&dyn GamePack>) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn game(&self, _pack: &str) -> Option<std::sync::Arc<march_gamepack::GameData>> {
        let tech = |id: &str| march_gamepack::GameObject {
            id: id.into(),
            name: id.into(),
            props: Default::default(),
        };
        let mut game = march_gamepack::GameData::default();
        game.objects.insert(
            "Technology".into(),
            vec![tech("infantry_weapons1"), tech("basic_machine_tools")],
        );
        Some(std::sync::Arc::new(game))
    }
}

/// After `extend technology ` completion offers the game's technologies
/// (the `name object` enum of the extend schema), nothing else.
#[test]
fn completion_after_extend_technology_offers_game_technologies() {
    let tmp = tempfile::tempdir().unwrap();
    let a = uri(&tmp.path().join("a.march"));
    let mut c = Client::start_with(Config {
        semantics: || Box::new(WithTechnologies),
        ..Config::new(HOI4)
    });
    c.open(&a, "extend technology inf\n");
    assert!(c.wait_diagnostics(&a).diagnostics.is_empty());
    let labels = completion_labels(&mut c, &a, 0, 21);
    assert!(
        labels.iter().any(|l| l == "infantry_weapons1"),
        "{labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "basic_machine_tools"),
        "{labels:?}"
    );
    assert!(!labels.iter().any(|l| l == "event"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "technology"), "{labels:?}");
    c.shutdown();
}
