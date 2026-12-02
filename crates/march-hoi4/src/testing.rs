//! Hook "testRunner" (`march test`, `checks.toml [tests]`): the build calls
//! it once, in debug builds only, with a synthetic declaration whose
//! children are every `test`. Writes `events/<mod_id>_tests.txt`: one hidden
//! event `<runner id>` whose `immediate` runs the tests in order and logs the
//! `MARCH_TEST` protocol to game.log with the `log` effect:
//!
//! ```text
//! MARCH_TEST BEGIN <run>
//! MARCH_TEST <test id> <n> PASS|FAIL     (n = expect, from 1)
//! MARCH_TEST END <run>
//! ```
//!
//! Fields are separated by spaces, not `|`: the 1.20 `log` documentation
//! reserves `category|log`. A test with a `for` target runs inside
//! `<TAG> = { … }`; without one, in the country the event is fired for.
//! Code: E1315 test without `expect`.

use crate::util::*;
use march_codegen::scope_keys;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::{IrBlock, IrDecl};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxValue};

pub(crate) struct TestRunnerHook;

const MARKER: &str = "MARCH_TEST";

fn log(message: String) -> PdxNode {
    kv("log", PdxValue::Str(format!("{MARKER} {message}")))
}

fn run_test(test: &IrDecl) -> Result<Vec<PdxNode>, Diagnostic> {
    let id = &test.generated_id;
    let mut nodes = block_nodes(test, "setup").unwrap_or_default();
    let expects: Vec<&IrDecl> = test
        .children
        .iter()
        .filter(|c| c.construct == "expect")
        .collect();
    if expects.is_empty() {
        return Err(
            Diagnostic::error("E1315", "this test has no `expect`", test.span).with_help(
                "add `expect { <condition> }`: a test that checks nothing always passes",
            ),
        );
    }
    for (i, expect) in expects.iter().enumerate() {
        let n = i + 1;
        let limit = match expect.blocks.get("body") {
            Some(IrBlock::Trigger(t)) => march_codegen::lower_trigger(t, &ctx()),
            _ => Vec::new(),
        };
        nodes.push(block(
            "if",
            vec![block("limit", limit), log(format!("{id} {n} PASS"))],
        ));
        nodes.push(block("else", vec![log(format!("{id} {n} FAIL"))]));
    }
    if let Some(target) = &test.for_target {
        for key in scope_keys(target, &ctx()).iter().rev() {
            nodes = vec![block(key, nodes)];
        }
    }
    Ok(nodes)
}

impl LoweringHook for TestRunnerHook {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let decl = &input.decl;
        let id = &decl.generated_id;
        let namespace = id.split('.').next().unwrap_or(id);
        let run = field_ident(decl, "run", "");

        let mut immediate = vec![log(format!("BEGIN {run}"))];
        let mut errors = Vec::new();
        for test in &decl.children {
            match run_test(test) {
                Ok(nodes) => immediate.extend(nodes),
                Err(d) => errors.push(d),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        immediate.push(log(format!("END {run}")));

        let event = block(
            "country_event",
            vec![
                kv("id", ident(id.clone())),
                kv("hidden", yes()),
                kv("is_triggered_only", yes()),
                block("immediate", immediate),
            ],
        );
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!("events/{}_tests.txt", input.mod_id),
                nodes: vec![kv("add_namespace", ident(namespace)), event],
            }],
            loc: Vec::new(),
            ..Default::default()
        })
    }
}
