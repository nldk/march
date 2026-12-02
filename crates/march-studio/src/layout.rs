//! The docked panel layout and open scene tabs, remembered per project in
//! `.march-studio/layout.json` (spec §8).

use egui_dock::{DockState, NodeIndex, NodePath};
use march_edit::DeclPath;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Folder in the project for Studio UI state (git-ignored by `march new`).
pub const STATE_DIR: &str = ".march-studio";
pub const LAYOUT_FILE: &str = "layout.json";
const LAYOUT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SceneKind {
    FocusTree,
    Event,
    /// A decision category (Studio part 3).
    DecisionCategory,
    /// A national spirit (Studio part 3).
    Spirit,
    /// A `.march` file in a code editor tab.
    Code,
    /// The character editor (Studio part 3).
    Character,
    /// A country's starting position (Studio part 4).
    CountrySetup,
}

/// One open editor. `segments` is the declaration path inside `file`
/// (empty for a code tab).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SceneTab {
    pub kind: SceneKind,
    pub file: PathBuf,
    pub segments: Vec<(String, String)>,
}

impl SceneTab {
    pub fn code(file: &Path) -> SceneTab {
        SceneTab {
            kind: SceneKind::Code,
            file: file.to_owned(),
            segments: Vec::new(),
        }
    }
    pub fn decl_view(kind: SceneKind, decl: &DeclPath) -> SceneTab {
        SceneTab {
            kind,
            file: decl.file.clone(),
            segments: decl.segments.clone(),
        }
    }
    pub fn decl(&self) -> Option<DeclPath> {
        (!self.segments.is_empty()).then(|| DeclPath {
            file: self.file.clone(),
            segments: self.segments.clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tab {
    Hierarchy,
    Inspector,
    Project,
    Console,
    /// The scene area's home tab (overview and hints); never closed, so
    /// new scene tabs always have a place to open.
    Start,
    Scene(SceneTab),
    /// The game map (Studio part 2), a scene tab.
    Map,
}

/// Hierarchy left, scene centre, Inspector right, Project and Console
/// below the scene (the mockup's arrangement).
pub fn default_layout() -> DockState<Tab> {
    let mut state = DockState::new(vec![Tab::Start]);
    let tree = state.main_surface_mut();
    let [centre, _] = tree.split_left(NodeIndex::root(), 0.18, vec![Tab::Hierarchy]);
    // The Inspector needs room for a label column and typed inputs.
    let [centre, _] = tree.split_right(centre, 0.66, vec![Tab::Inspector]);
    let [_, bottom] = tree.split_below(centre, 0.68, vec![Tab::Project]);
    tree.split_right(bottom, 0.5, vec![Tab::Console]);
    state
}

#[derive(Serialize, Deserialize)]
struct LayoutFile {
    version: u32,
    dock: DockState<Tab>,
}

pub fn layout_path(root: &Path) -> PathBuf {
    root.join(STATE_DIR).join(LAYOUT_FILE)
}

/// The saved layout, or the default when there is none or it cannot be
/// read (old version, hand-edited, corrupt).
pub fn load_layout(root: &Path) -> DockState<Tab> {
    std::fs::read_to_string(layout_path(root))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|mut v| {
            finite_rects(&mut v);
            serde_json::from_value::<LayoutFile>(v).ok()
        })
        .filter(|f| f.version == LAYOUT_VERSION && has_start(&f.dock))
        .map_or_else(default_layout, |f| f.dock)
}

fn has_start(dock: &DockState<Tab>) -> bool {
    dock.iter_all_tabs().any(|(_, t)| *t == Tab::Start)
}

pub fn save_layout(root: &Path, dock: &DockState<Tab>) -> std::io::Result<()> {
    let path = layout_path(root);
    std::fs::create_dir_all(path.parent().expect("has parent"))?;
    let file = LayoutFile {
        version: LAYOUT_VERSION,
        dock: dock.clone(),
    };
    let mut value = serde_json::to_value(&file).map_err(std::io::Error::other)?;
    finite_rects(&mut value);
    let text = serde_json::to_string_pretty(&value).map_err(std::io::Error::other)?;
    std::fs::write(path, text)
}

/// Panel rectangles not laid out yet are infinite, which JSON writes as
/// `null` and cannot read back; they are recomputed every frame, so zero.
fn finite_rects(value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            let point = map.len() == 2 && map.contains_key("x") && map.contains_key("y");
            for v in map.values_mut() {
                if point && v.is_null() {
                    *v = Value::from(0.0);
                } else {
                    finite_rects(v);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(finite_rects),
        _ => {}
    }
}

/// Focuses `tab` if it is open, else opens it next to the other scene tabs.
pub fn open_tab(dock: &mut DockState<Tab>, tab: Tab) {
    if let Some(path) = dock.find_tab(&tab) {
        let _ = dock.set_active_tab(path);
        dock.set_focused_node_and_surface(NodePath {
            surface: path.surface,
            node: path.node,
        });
        return;
    }
    let home = dock
        .find_tab_from(|t| matches!(t, Tab::Scene(_)))
        .or_else(|| dock.find_tab(&Tab::Start));
    match home {
        Some(path) => {
            let node = NodePath {
                surface: path.surface,
                node: path.node,
            };
            if let Ok(leaf) = dock.leaf_mut(node) {
                leaf.append_tab(tab);
                let last = leaf.len() - 1;
                let _ = leaf.set_active_tab(last);
            }
            dock.set_focused_node_and_surface(node);
        }
        None => dock.push_to_first_leaf(tab),
    }
}

/// Every open scene tab.
pub fn scene_tabs(dock: &DockState<Tab>) -> Vec<SceneTab> {
    dock.iter_all_tabs()
        .filter_map(|(_, t)| match t {
            Tab::Scene(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(dock: &DockState<Tab>) -> Vec<Tab> {
        dock.iter_all_tabs().map(|(_, t)| t.clone()).collect()
    }

    #[test]
    fn layout_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut dock = default_layout();
        let decl = DeclPath {
            file: "src/main.march".into(),
            segments: vec![("event".into(), "A".into())],
        };
        open_tab(
            &mut dock,
            Tab::Scene(SceneTab::decl_view(SceneKind::Event, &decl)),
        );
        open_tab(
            &mut dock,
            Tab::Scene(SceneTab::code(Path::new("src/main.march"))),
        );
        let tree = dock.main_surface_mut();
        tree.split_below(
            NodeIndex::root(),
            0.9,
            vec![Tab::Scene(SceneTab::code(Path::new("b.march")))],
        );
        save_layout(dir.path(), &dock).unwrap();
        assert!(dir.path().join(".march-studio/layout.json").is_file());
        let loaded = load_layout(dir.path());
        assert_eq!(tabs(&loaded), tabs(&dock));
        let json = |d: &DockState<Tab>| {
            let mut v = serde_json::to_value(d).unwrap();
            finite_rects(&mut v);
            v
        };
        assert_eq!(json(&loaded), json(&dock), "splits, fractions and tabs");
        assert_eq!(scene_tabs(&loaded).len(), 3);
        assert!(
            scene_tabs(&loaded)
                .iter()
                .any(|t| t.decl() == Some(decl.clone()))
        );
    }

    #[test]
    fn broken_layout_file_falls_back_to_default() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".march-studio")).unwrap();
        for text in ["{ not json", "{\"version\": 99, \"dock\": null}", ""] {
            std::fs::write(layout_path(dir.path()), text).unwrap();
            assert_eq!(tabs(&load_layout(dir.path())), tabs(&default_layout()));
        }
    }

    #[test]
    fn opening_an_open_tab_focuses_it_instead_of_duplicating() {
        let mut dock = default_layout();
        let tab = Tab::Scene(SceneTab::code(Path::new("a.march")));
        open_tab(&mut dock, tab.clone());
        open_tab(&mut dock, tab.clone());
        assert_eq!(tabs(&dock).iter().filter(|t| **t == tab).count(), 1);
        let start = dock.find_tab(&Tab::Start).unwrap();
        let scene = dock.find_tab(&tab).unwrap();
        assert_eq!(start.node, scene.node, "scene tabs open next to Start");
    }
}
