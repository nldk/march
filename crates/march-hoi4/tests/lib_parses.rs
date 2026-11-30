//! The pack's construct declarations must parse with the real parser.
use march_diagnostics::{FileId, Severity};
use std::path::Path;

#[test]
fn pack_lib_files_parse_without_errors() {
    let lib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/hoi4/lib");
    let mut checked = 0;
    for entry in std::fs::read_dir(&lib).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "march") {
            let text = std::fs::read_to_string(&path).unwrap();
            let (_, diags) = march_syntax::parse(FileId(0), &text);
            let errors: Vec<_> = diags
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{}: {errors:#?}", path.display());
            checked += 1;
        }
    }
    assert!(checked >= 3);
}

/// The `test` construct's documented usage parses (checking it is track B's).
#[test]
fn test_declarations_parse() {
    let src = "test \"Belgium gets factories\" for BEL {\n\
               \x20   setup { capital.civilianFactories += 2 }\n\
               \x20   expect { capital.civilianFactories >= 2 }\n\
               \x20   expect { stability > 10% }\n\
               }\n\
               test Anywhere for Country {\n\
               \x20   expect { !atWar }\n\
               }\n";
    let (file, diags) = march_syntax::parse(FileId(0), src);
    assert!(diags.is_empty(), "{diags:#?}");
    assert_eq!(file.items.len(), 2);
}
