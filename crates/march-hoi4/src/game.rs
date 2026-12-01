//! Game data read from the installed game (contract 2 §5): country tags and
//! states, with English names. Files are read tolerantly: script problems in
//! a game file never fail the build.

use crate::docs::game_version;
use march_diagnostics::FileId;
use march_gamepack::data::PackError;
use march_gamepack::{GameData, GameObject};
use march_pdx::reader::{read_loc, read_script};
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Files in `dir` with extension `ext`, sorted; missing folder → none.
pub(crate) fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ext))
        .collect();
    out.sort();
    out
}

pub(crate) fn read_text(path: &Path) -> Option<String> {
    std::fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub(crate) fn script(path: &Path) -> Vec<PdxNode> {
    read_text(path)
        .map(|t| read_script(&t, FileId(0)).0)
        .unwrap_or_default()
}

/// English localisation; `replace/` files win.
pub(crate) fn english_loc(install: &Path) -> HashMap<String, String> {
    let dir = install.join("localisation/english");
    let mut loc = HashMap::new();
    for path in files(&dir, "yml")
        .into_iter()
        .chain(files(&dir.join("replace"), "yml"))
    {
        if let Some(text) = read_text(&path) {
            loc.extend(read_loc(&text, FileId(0)).1);
        }
    }
    loc
}

pub(crate) fn scalar(value: &PdxValue) -> Option<String> {
    match value {
        PdxValue::Ident(s) | PdxValue::Str(s) => Some(s.clone()),
        PdxValue::Int(i) => Some(i.to_string()),
        PdxValue::Fixed(f) => Some(f.to_string()),
        _ => None,
    }
}

pub(crate) fn child<'a>(nodes: &'a [PdxNode], key: &str) -> Option<&'a PdxValue> {
    nodes.iter().find(|n| n.key == key).map(|n| &n.value)
}

fn is_tag(s: &str) -> bool {
    s.len() == 3
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

pub(crate) fn countries(install: &Path, loc: &HashMap<String, String>) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in files(&install.join("common/country_tags"), "txt") {
        for node in script(&path) {
            if node.key == "dynamic_tags" {
                // Tags after this line are temporary civil-war tags.
                break;
            }
            if is_tag(&node.key) && seen.insert(node.key.clone()) {
                let mut props = BTreeMap::new();
                if let Some(file) = scalar(&node.value) {
                    props.insert("file".to_string(), file);
                }
                out.push(GameObject {
                    name: loc.get(&node.key).cloned().unwrap_or(node.key.clone()),
                    id: node.key,
                    props,
                });
            }
        }
    }
    out
}

/// `Île-de-France` → `IleDeFrance`; `None` if it does not start with a letter.
pub(crate) fn pascal_name(display: &str) -> Option<String> {
    let name: String = march_project::naming::sanitize(display)
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut chars = p.chars();
            let first = chars.next().expect("non-empty").to_ascii_uppercase();
            std::iter::once(first).chain(chars).collect::<String>()
        })
        .collect();
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        .then_some(name)
}

fn states(install: &Path, loc: &HashMap<String, String>, tags: &HashSet<&str>) -> Vec<GameObject> {
    let mut out: Vec<(i64, GameObject)> = Vec::new();
    for path in files(&install.join("history/states"), "txt") {
        for node in script(&path) {
            let PdxValue::Block(body) = &node.value else {
                continue;
            };
            if node.key != "state" {
                continue;
            }
            let Some(PdxValue::Int(id)) = child(body, "id") else {
                continue;
            };
            let key = child(body, "name").and_then(scalar);
            let name = key
                .as_ref()
                .and_then(|k| loc.get(k).cloned())
                .or(key)
                .unwrap_or_else(|| format!("STATE_{id}"));
            let mut props = BTreeMap::new();
            if let Some(PdxValue::Block(history)) = child(body, "history")
                && let Some(owner) = child(history, "owner").and_then(scalar)
            {
                props.insert("owner".to_string(), owner);
            }
            if let Some(c) = child(body, "state_category").and_then(scalar) {
                props.insert("category".to_string(), c);
            }
            if let Some(m) = child(body, "manpower").and_then(scalar) {
                props.insert("manpower".to_string(), m);
            }
            out.push((
                *id,
                GameObject {
                    id: id.to_string(),
                    name,
                    props,
                },
            ));
        }
    }
    out.sort_by_key(|(id, _)| *id);
    out.dedup_by_key(|(id, _)| *id);
    let mut states: Vec<GameObject> = out.into_iter().map(|(_, o)| o).collect();

    // Predeclared PascalCase names: only from real localisation, only when unique.
    let candidates: Vec<Option<String>> = states
        .iter()
        .map(|s| {
            let localised = !s.name.starts_with("STATE_");
            localised.then(|| pascal_name(&s.name)).flatten()
        })
        .collect();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for name in candidates.iter().flatten() {
        *counts.entry(name.as_str()).or_default() += 1;
    }
    let unique: Vec<Option<String>> = candidates
        .iter()
        .map(|c| {
            c.as_ref()
                .filter(|n| counts[n.as_str()] == 1 && !tags.contains(n.as_str()))
                .cloned()
        })
        .collect();
    for (state, name) in states.iter_mut().zip(unique) {
        if let Some(name) = name {
            state.props.insert("march_name".to_string(), name);
        }
    }
    states
}

pub(crate) fn load(install: &Path) -> Result<GameData, PackError> {
    let version = game_version(install)?;
    let loc = english_loc(install);
    let countries = countries(install, &loc);
    let tags: HashSet<&str> = countries.iter().map(|c| c.id.as_str()).collect();
    let states = states(install, &loc, &tags);
    let mut objects = BTreeMap::new();
    objects.insert("Country".to_string(), countries);
    objects.insert("State".to_string(), states);
    crate::game_enums::load(install, &mut objects);
    Ok(GameData { version, objects })
}
