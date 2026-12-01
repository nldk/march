//! The generated data layer (contract 2 §3): parses the game's
//! `effects_documentation.md` / `triggers_documentation.md` into pack data
//! with untyped (`raw`) parameters. The result is cached per game version
//! and never committed or shipped (Paradox's content, spec §7.3).

use crate::install::home;
use crate::manifest::PackManifest;
use march_gamepack::Os;
use march_gamepack::data::{
    CallDef, PackData, PackError, ParamDef, ParamType, ScopeDef, ValueDef, camel_case,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// `INDUSTRIAL_ORG` → `IndustrialOrg`. Overlay scope names follow the same
/// rule so generated and overlay entries agree.
pub fn scope_name(game_name: &str) -> String {
    game_name
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let lower = p.to_ascii_lowercase();
            let mut chars = lower.chars();
            match chars.next() {
                Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

struct Section<'a> {
    name: &'a str,
    lines: Vec<&'a str>,
}

/// Splits on `## name` headings outside code fences.
fn sections(text: &str) -> Vec<Section<'_>> {
    let mut out: Vec<Section> = Vec::new();
    let mut in_fence = false;
    for line in text.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence && let Some(name) = trimmed.strip_prefix("## ") {
            out.push(Section {
                name: name.trim(),
                lines: Vec::new(),
            });
            continue;
        }
        if let Some(s) = out.last_mut() {
            s.lines.push(trimmed);
        }
    }
    out
}

fn description(lines: &[&str]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for line in lines {
        let t = line.trim_start();
        if t.starts_with("* Supported Scopes:") || t.starts_with("* Supported Targets:") {
            continue;
        }
        if t.starts_with("```") {
            continue;
        }
        let line = line.trim_end();
        let line = ["#### ", "### "]
            .iter()
            .find_map(|h| line.strip_prefix(h))
            .unwrap_or(line);
        if line.is_empty() && out.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn parse_calls(text: &str, scopes: &mut Vec<ScopeDef>) -> Vec<CallDef> {
    let mut seen = HashSet::new();
    let mut calls = Vec::new();
    for section in sections(text) {
        let Some(scope_line) = section
            .lines
            .iter()
            .find_map(|l| l.trim().strip_prefix("* Supported Scopes:"))
        else {
            continue;
        };
        let name = section.name;
        if name.is_empty() || name.contains(char::is_whitespace) || !seen.insert(name) {
            continue;
        }
        let mut call_scopes = Vec::new();
        for game in scope_line.split(',').map(str::trim) {
            if game.is_empty() || game.eq_ignore_ascii_case("any") {
                continue;
            }
            let march = scope_name(game);
            if !scopes.iter().any(|s| s.game_name == game) {
                scopes.push(ScopeDef {
                    name: march.clone(),
                    game_name: game.to_string(),
                    bare_literal: false,
                    list: None,
                    equals_trigger: None,
                });
            }
            call_scopes.push(march);
        }
        // A call valid in any scope: empty list.
        if scope_line
            .split(',')
            .any(|s| s.trim().eq_ignore_ascii_case("any"))
        {
            call_scopes.clear();
        }
        calls.push(CallDef {
            game_name: name.to_string(),
            march_name: camel_case(name),
            scopes: call_scopes,
            params: vec![ParamDef {
                name: "value".into(),
                march_name: None,
                ty: ParamType::Raw,
                accepts_variable: false,
                unit: None,
                optional: false,
                ref_match: Default::default(),
                label: None,
            }],
            description: description(&section.lines),
            label: None,
            group: None,
        });
    }
    calls
}

/// Parses both documentation files into the generated layer.
pub fn parse_docs(effects_md: &str, triggers_md: &str) -> PackData {
    let mut scopes = Vec::new();
    let effects = parse_calls(effects_md, &mut scopes);
    let triggers = parse_calls(triggers_md, &mut scopes);
    PackData {
        scopes,
        effects,
        triggers,
        ..PackData::default()
    }
}

/// Adds the game values of `dynamic_variables_documentation.md` to `data`
/// (contract 2 §4.7): every `### name` entry with a `* description:` line
/// under a `## Dynamic variables for scope <scope>` heading. `global` values
/// get `scopes = []`; other scopes get a `[[scope]]` entry when missing. A
/// name listed under several scopes is one entry with all of them. Types are
/// unknown (`ty` unset: read as `Fixed`); the overlay types common ones.
pub fn parse_values(variables_md: &str, data: &mut PackData) {
    let lines: Vec<&str> = variables_md
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .collect();
    let is_entry = |i: usize| {
        lines[i + 1..]
            .iter()
            .find(|l| !l.trim().is_empty())
            .is_some_and(|l| l.trim_start().starts_with("* description:"))
    };
    let mut scope: Option<Option<String>> = None;
    let mut current: Option<usize> = None;
    let mut in_fence = false;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence {
            if let Some(rest) = line.strip_prefix("## ") {
                current = None;
                scope = rest
                    .trim()
                    .strip_prefix("Dynamic variables for scope ")
                    .map(|s| {
                        let game = s.trim().to_ascii_uppercase();
                        (game != "GLOBAL").then(|| value_scope(&game, data))
                    });
                continue;
            }
            if let (Some(name), Some(sc)) = (line.strip_prefix("### "), &scope)
                && is_entry(i)
            {
                let name = name.trim();
                if name.is_empty() || name.contains(char::is_whitespace) {
                    current = None;
                    continue;
                }
                let idx = match data.values.iter().position(|v| v.game_name == name) {
                    Some(idx) => idx,
                    None => {
                        data.values.push(ValueDef {
                            game_name: name.to_owned(),
                            march_name: camel_case(name),
                            scopes: Vec::new(),
                            ty: None,
                            unit: None,
                            description: String::new(),
                        });
                        data.values.len() - 1
                    }
                };
                let v = &mut data.values[idx];
                if let Some(sc) = sc
                    && !v.scopes.contains(sc)
                {
                    v.scopes.push(sc.clone());
                }
                // Text of the first scope's entry only.
                current = v.description.is_empty().then_some(idx);
                continue;
            }
        }
        let Some(idx) = current else { continue };
        if t.starts_with("```") || t.starts_with("* (Auto generated") {
            continue;
        }
        let text = match t.strip_prefix("* description:") {
            Some(rest) => rest.trim().trim_start_matches("![MD]").trim(),
            None => line
                .strip_prefix("### ")
                .map(str::trim)
                .unwrap_or_else(|| line.trim_end()),
        };
        let desc = &mut data.values[idx].description;
        if text.is_empty() {
            if !desc.is_empty() && !desc.ends_with('\n') {
                desc.push('\n');
            }
            continue;
        }
        if !desc.is_empty() && !desc.ends_with('\n') {
            desc.push('\n');
        }
        desc.push_str(text);
    }
    for v in &mut data.values {
        v.description = v.description.trim().to_owned();
    }
}

/// MARCH scope name of a documentation scope (`UNIT_LEADER` →
/// `UnitLeader`), adding a `[[scope]]` entry when it is new.
fn value_scope(game: &str, data: &mut PackData) -> String {
    if let Some(s) = data.scopes.iter().find(|s| s.game_name == game) {
        return s.name.clone();
    }
    let name = scope_name(game);
    data.scopes.push(ScopeDef {
        name: name.clone(),
        game_name: game.to_owned(),
        bare_literal: false,
        list: None,
        equals_trigger: None,
    });
    name
}

/// `<user cache>/march/packs/hoi4`.
pub fn default_cache_dir() -> Option<PathBuf> {
    let base = match Os::current() {
        Os::Linux => std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home().map(|h| h.join(".cache")))?,
        Os::MacOs => home()?.join("Library/Caches"),
        Os::Windows => PathBuf::from(std::env::var_os("LOCALAPPDATA")?),
    };
    Some(base.join("march/packs/hoi4"))
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> PackError + '_ {
    move |source| PackError::Io {
        path: path.to_owned(),
        source,
    }
}

/// The installed game's version (`rawVersion` in `launcher-settings.json`).
pub(crate) fn game_version(install: &Path) -> Result<Option<String>, PackError> {
    let path = install.join("launcher-settings.json");
    let text = std::fs::read_to_string(&path).map_err(io_err(&path))?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| PackError::Io {
        path: path.clone(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
    })?;
    Ok(json["rawVersion"].as_str().map(str::to_owned))
}

/// `march pack sync`: writes `<cache>/<game version>/generated.toml` from
/// the installed game's documentation unless it already exists for this
/// version. Returns its path. Documentation paths come from the bundled
/// pack's `pack.toml`; use [`crate::Hoi4Pack::sync_generated`] for a pack
/// loaded from elsewhere.
pub fn sync_generated(install: &Path, cache: &Path) -> Result<PathBuf, PackError> {
    let manifest = PackManifest::load(&crate::Hoi4Pack::bundled_root().join("pack.toml"))?;
    sync_with(install, cache, &manifest)
}

/// `<cache>/<game version>/generated.toml` for the game at `install`, with
/// the version read from `launcher-settings.json`.
pub(crate) fn cached_path(install: &Path, cache: &Path) -> Result<PathBuf, PackError> {
    cached(install, cache).map(|(_, path)| path)
}

fn cached(install: &Path, cache: &Path) -> Result<(String, PathBuf), PackError> {
    let version = game_version(install)?.unwrap_or_else(|| "unknown".into());
    let folder: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = cache.join(folder).join("generated.toml");
    Ok((version, path))
}

/// Marks the shape of the generated layer; a cached file without the
/// current line was written by an older MARCH and is regenerated.
const FORMAT_LINE: &str = "# march generated layer format: 2 (effects, triggers, values)";

fn current_format(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| t.lines().take(5).any(|l| l == FORMAT_LINE))
}

pub(crate) fn sync_with(
    install: &Path,
    cache: &Path,
    manifest: &PackManifest,
) -> Result<PathBuf, PackError> {
    let (version, out) = cached(install, cache)?;
    let dir = out.parent().expect("has a version folder").to_owned();
    if out.is_file() && current_format(&out) {
        return Ok(out);
    }
    let read = |rel: &str| {
        let path = install.join(rel);
        std::fs::read_to_string(&path).map_err(io_err(&path))
    };
    let mut data = parse_docs(
        &read(&manifest.effects_doc)?,
        &read(&manifest.triggers_doc)?,
    );
    // Older games have no dynamic variables documentation: no values.
    if let Some(doc) = &manifest.variables_doc
        && let Ok(text) = std::fs::read_to_string(install.join(doc))
    {
        parse_values(&text, &mut data);
    }
    let text = toml::to_string(&data).map_err(|e| PackError::Io {
        path: out.clone(),
        source: std::io::Error::other(e),
    })?;
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let tmp = dir.join(format!("generated.toml.{}.tmp", std::process::id()));
    let header = format!(
        "# Generated by march from the installed game's documentation (version {version}).\n\
         # Not to be committed or shipped.\n{FORMAT_LINE}\n"
    );
    std::fs::write(&tmp, header + &text).map_err(io_err(&tmp))?;
    std::fs::rename(&tmp, &out).map_err(io_err(&out))?;
    Ok(out)
}
