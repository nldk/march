//! The generated data layer (contract 2 §3): parses the game's
//! `effects_documentation.md` / `triggers_documentation.md` into pack data
//! with untyped (`raw`) parameters. The result is cached per game version
//! and never committed or shipped (Paradox's content, spec §7.3).

use crate::manifest::PackManifest;
use march_gamepack::data::{
    CallDef, GoodWhen, ModifierDef, PackData, PackError, ParamDef, ParamType, ParamUnit, ScopeDef,
    ValueDef, camel_case,
};
use march_gamepack::platform::UserDirs;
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
                    every_effect: None,
                    reference_only: false,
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

/// One `## name` entry of `modifiers_documentation.md`.
struct ModifierDoc {
    /// Game name; templates (`production_speed_<Building>_factor`) keep
    /// their `<…>` placeholder.
    name: String,
    boolean: bool,
    categories: Vec<String>,
    description: String,
    /// `Modified types` of a template.
    types: Vec<String>,
}

fn modifier_docs(md: &str) -> Vec<ModifierDoc> {
    let mut out = Vec::new();
    for section in sections(md) {
        // Templates: `<span id="…"></span>production_speed_<Building>_factor`.
        let name = match section.name.rfind("</span>") {
            Some(i) => section.name[i + "</span>".len()..].trim(),
            None => section.name,
        };
        let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '<' | '>');
        if name.is_empty() || !name.chars().all(valid) {
            continue;
        }
        let mut doc = ModifierDoc {
            name: name.to_owned(),
            boolean: false,
            categories: Vec::new(),
            description: String::new(),
            types: Vec::new(),
        };
        let mut typed = false;
        let list = |rest: &str| -> Vec<String> {
            rest.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        };
        for line in &section.lines {
            let t = line.trim();
            if t == "* Boolean" {
                doc.boolean = true;
                typed = true;
            } else if t.starts_with("* Number with") {
                typed = true;
            } else if let Some(rest) = t.strip_prefix("* **Categories**:") {
                doc.categories = list(rest);
            } else if let Some(rest) = t.strip_prefix("* **Description**:") {
                doc.description = rest.trim().to_owned();
            } else if let Some(rest) = t.strip_prefix("* **Modified types**:") {
                doc.types = list(rest);
            }
        }
        if typed {
            out.push(doc);
        }
    }
    out
}

/// Adds the modifiers of `modifiers_documentation.md` to `data` (contract
/// 2 §4.8). Templates (`production_speed_<Building>_factor`) are expanded
/// over their `Modified types`; a plain entry wins over an expansion. MARCH
/// name: camelCase with a trailing `_factor` dropped unless a modifier
/// without it exists; `_factor` modifiers are percentages; `Boolean` ones
/// are `bool`, the rest untyped (`Fixed`).
pub fn parse_modifiers(md: &str, data: &mut PackData) {
    let docs = modifier_docs(md);
    let mut entries: Vec<(String, &ModifierDoc)> = Vec::new();
    let mut seen = HashSet::new();
    for doc in docs.iter().filter(|d| !d.name.contains('<')) {
        if seen.insert(doc.name.clone()) {
            entries.push((doc.name.clone(), doc));
        }
    }
    for doc in docs.iter().filter(|d| d.name.contains('<')) {
        let (Some(open), Some(close)) = (doc.name.find('<'), doc.name.find('>')) else {
            continue;
        };
        for ty in &doc.types {
            let name = format!("{}{ty}{}", &doc.name[..open], &doc.name[close + 1..]);
            if !name.contains('<') && seen.insert(name.clone()) {
                entries.push((name, doc));
            }
        }
    }
    for (name, doc) in entries {
        let base = name.strip_suffix("_factor");
        let march = match base {
            Some(b) if !seen.contains(b) => camel_case(b),
            _ => camel_case(&name),
        };
        data.modifiers.push(ModifierDef {
            game_name: name.clone(),
            march_name: march,
            ty: doc.boolean.then_some(ParamType::Bool),
            unit: base.and(Some(ParamUnit::Percent)).filter(|_| !doc.boolean),
            categories: doc.categories.clone(),
            label: String::new(),
            group: String::new(),
            description: doc.description.clone(),
            good_when: good_when_of(&name),
        });
    }
}

/// How the game colours a documented modifier (the documentation does not
/// say): costs, times, attrition, consumption, upkeep, penalties, losses,
/// tension and consumer goods are bad when higher, unless they apply to the
/// enemy or reduce the bad thing. The overlay's `good_when` wins over this.
pub fn modifier_good_when(name: &str) -> GoodWhen {
    const BAD: &[&str] = &[
        "cost",
        "_time",
        "attrition",
        "consumption",
        "upkeep",
        "penalty",
        "_loss",
        "tension",
        "consumer_goods",
    ];
    const UNLESS: &[&str] = &["reduction", "trickleback", "bonus"];
    let bad = BAD.iter().any(|b| name.contains(b))
        && !name.starts_with("enemy_")
        && !UNLESS.iter().any(|u| name.contains(u));
    if bad {
        GoodWhen::Lower
    } else {
        GoodWhen::Higher
    }
}

/// [`modifier_good_when`] as stored (`None` for the default).
fn good_when_of(name: &str) -> Option<GoodWhen> {
    Some(modifier_good_when(name)).filter(|g| *g != GoodWhen::Higher)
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
        every_effect: None,
        reference_only: false,
    });
    name
}

/// `<user cache>/march/packs/hoi4`.
pub fn default_cache_dir() -> Option<PathBuf> {
    let base = UserDirs::current().cache?;
    Some(base.join("march").join("packs").join("hoi4"))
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
const FORMAT_LINE: &str =
    "# march generated layer format: 4 (effects, triggers, values, modifiers, good_when)";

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
    if let Some(doc) = &manifest.modifiers_doc
        && let Ok(text) = std::fs::read_to_string(install.join(doc))
    {
        parse_modifiers(&text, &mut data);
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
