//! The user guide (`docs/guide/`) and `README.md` stay true to the code:
//! every ```` ```march ```` snippet parses, and the CLI reference names every
//! command and flag of the real `--help` output.
//!
//! Snippets that are wrong on purpose are fenced ```` ```march-invalid ````.

use march_diagnostics::FileId;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `docs/guide/*.md` and `README.md`, sorted.
fn guide_files() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(repo().join("docs/guide"))
        .expect("docs/guide exists")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    files.sort();
    files.push(repo().join("README.md"));
    files
}

/// A fenced code block: info string, first line number (1-based), text.
struct Block {
    lang: String,
    line: usize,
    text: String,
}

fn blocks(markdown: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut open: Option<(String, usize, String, usize)> = None; // lang, line, text, indent
    for (i, line) in markdown.lines().enumerate() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        match &mut open {
            None => {
                if let Some(info) = trimmed.strip_prefix("```") {
                    open = Some((info.trim().to_owned(), i + 2, String::new(), indent));
                }
            }
            Some((lang, start, text, indent)) => {
                if trimmed.starts_with("```") && trimmed.trim() == "```" {
                    out.push(Block {
                        lang: std::mem::take(lang),
                        line: *start,
                        text: std::mem::take(text),
                    });
                    open = None;
                } else {
                    let cut = line.len().min(*indent);
                    let body = if line[..cut].trim().is_empty() {
                        &line[cut..]
                    } else {
                        line
                    };
                    text.push_str(body);
                    text.push('\n');
                }
            }
        }
    }
    assert!(open.is_none(), "unclosed code fence");
    out
}

#[test]
fn guide_march_snippets_parse() {
    let mut count = 0;
    let mut failures = Vec::new();
    for file in guide_files() {
        let markdown =
            std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        for block in blocks(&markdown) {
            let place = format!("{}:{}", file.display(), block.line);
            match block.lang.as_str() {
                "march" => {
                    count += 1;
                    let (_, diags) = march_syntax::parse(FileId(0), &block.text);
                    if !diags.is_empty() {
                        let codes: Vec<String> = diags
                            .iter()
                            .map(|d| format!("{} {}", d.code, d.message))
                            .collect();
                        failures.push(format!("{place}: {codes:?}"));
                    }
                }
                "march-invalid" => {}
                other if other.starts_with("mar") => {
                    failures.push(format!("{place}: unknown fence language `{other}`"))
                }
                _ => {}
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(count >= 20, "only {count} march snippets in the guide");
}

fn help(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_march"))
        .args(args)
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// Subcommand names listed under `Commands:` (without `help`).
fn subcommands(help: &str) -> Vec<String> {
    help.lines()
        .skip_while(|l| !l.starts_with("Commands:"))
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|c| *c != "help")
        .map(str::to_owned)
        .collect()
}

/// Every `--long` flag in a help text (without `--help`/`--version`).
fn long_flags(help: &str) -> Vec<String> {
    let mut flags: Vec<String> = help
        .split(|c: char| c.is_whitespace() || c == ',' || c == '[' || c == ']')
        .filter(|w| w.starts_with("--") && w.len() > 2)
        .map(|w| {
            w.trim_end_matches(|c: char| !c.is_alphanumeric())
                .to_owned()
        })
        .filter(|w| w != "--help" && w != "--version")
        .collect();
    flags.sort();
    flags.dedup();
    flags
}

#[test]
fn cli_reference_covers_help() {
    let reference = std::fs::read_to_string(repo().join("docs/guide/03-cli-reference.md"))
        .expect("docs/guide/03-cli-reference.md exists");
    let mut missing = Vec::new();
    let top = help(&[]);
    let commands = subcommands(&top);
    assert!(commands.contains(&"build".to_owned()), "{top}");
    for command in commands {
        let text = help(&[&command]);
        let nested = subcommands(&text);
        let mut paths = vec![vec![command.clone()]];
        paths.extend(nested.iter().map(|n| vec![command.clone(), n.clone()]));
        for path in paths {
            let args: Vec<&str> = path.iter().map(String::as_str).collect();
            let heading = format!("`march {}", args.join(" "));
            if !reference.contains(&heading) {
                missing.push(format!("command {heading}`"));
            }
            for flag in long_flags(&help(&args)) {
                if !reference.contains(&format!("`{flag}")) {
                    missing.push(format!("march {}: {flag}", args.join(" ")));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "missing from the CLI reference:\n{}",
        missing.join("\n")
    );
}
