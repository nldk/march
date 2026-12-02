//! Changes to the real game's objects found by key (language gaps 2,
//! Track A): `PatchTarget::Holder` on the installed game's technology
//! files. Ignored: needs the game installed.

use march_build::build::CheckEnv;
use march_build::game_patch::patched_files;
use march_diagnostics::{FileId, Span};
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use march_ir::ir::{FilePatch, PatchStep, PatchTarget};
use march_pdx::patch::PatchOp;
use march_pdx::{Fixed, PdxValue};
use std::fs;

fn change(tech: &str, key: &str, value: PdxValue) -> FilePatch {
    let span = Span::new(FileId(0), 0, 1);
    let within = vec!["technologies".to_string(), tech.to_string()];
    FilePatch {
        target: PatchTarget::Holder {
            dir: "common/technologies".into(),
            path: within.clone(),
        },
        steps: vec![PatchStep {
            within,
            op: PatchOp::Set {
                path: vec![key.into()],
                value,
            },
            carry: Vec::new(),
            carry_from: None,
            span,
        }],
        span,
    }
}

/// Two changes to two technologies of `infantry.txt`: one output file,
/// which differs from the game's (written by the same writer) only in
/// those two values.
#[test]
#[ignore = "needs the game installed"]
fn real_game_holder_patches_infantry_once() {
    let pack = Hoi4Pack::bundled().unwrap();
    let Some(install) = pack.detect_install() else {
        eprintln!("skipped: no game install found");
        return;
    };
    eprintln!("install: {}", install.display());
    let patches = vec![
        change(
            "infantry_weapons1",
            "research_cost",
            PdxValue::Fixed(Fixed(800)),
        ),
        change("infantry_weapons2", "start_year", PdxValue::Int(1937)),
    ];
    let env = CheckEnv {
        game_install: Some(install.clone()),
        ..CheckEnv::default()
    };
    let (files, diags) = patched_files(&patches, &pack, &env);
    assert!(diags.is_empty(), "{diags:#?}");
    assert_eq!(
        files.len(),
        1,
        "{:?}",
        files.iter().map(|f| &f.0).collect::<Vec<_>>()
    );
    assert_eq!(files[0].0, "common/technologies/infantry.txt");
    let out = String::from_utf8(files[0].1.clone()).unwrap();
    let game = fs::read_to_string(install.join("common/technologies/infantry.txt")).unwrap();
    let (nodes, _) =
        march_pdx::reader::read_script_verbatim(game.trim_start_matches('\u{feff}'), FileId(0));
    let original = march_pdx::write_script(&nodes);
    let ours: Vec<&str> = out
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.starts_with("# Patched by MARCH") && !l.starts_with("# Rebuild after"))
        .collect();
    let theirs: Vec<&str> = original.lines().collect();
    let changed: Vec<String> = ours
        .iter()
        .zip(&theirs)
        .filter(|(a, b)| a != b)
        .map(|(a, b)| format!("{b}  =>  {a}"))
        .collect();
    assert_eq!(ours.len(), theirs.len(), "{changed:#?}");
    assert_eq!(changed.len(), 2, "{changed:#?}");
    assert!(
        changed[0].contains("research_cost") && changed[0].contains("0.8"),
        "{changed:#?}"
    );
    assert!(
        changed[1].contains("start_year") && changed[1].contains("1937"),
        "{changed:#?}"
    );
}
