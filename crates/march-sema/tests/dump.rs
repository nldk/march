//! Manual inspection helper: `MARCH_DUMP=file cargo test --test dump -- --nocapture`.
mod support;

use support::*;

#[test]
fn dump() {
    let Ok(name) = std::env::var("MARCH_DUMP") else {
        return;
    };
    let path = format!("{}/../../examples/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).unwrap();
    let out = if std::env::var("MARCH_GAME").is_ok() {
        run_game(&text)
    } else {
        run(&text)
    };
    for d in &out.diagnostics {
        println!("DIAG {} {} @{}", d.code, d.message, d.primary.span.start);
    }
    for i in &out.items {
        println!("{i:#?}");
    }
    for f in &out.functions {
        println!("FN {f:#?}");
    }
    let reg = out.construct_registry();
    let cg = march_codegen::generate(&out.codegen_input(MOD), &reg, &pack());
    for f in &cg.files {
        println!("=== {}\n{}", f.path, String::from_utf8_lossy(&f.bytes));
    }
    for d in &cg.diagnostics {
        println!("CGDIAG {} {}", d.code, d.message);
    }
}
