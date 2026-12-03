//! The research screen as the installed game lays it out (language gaps 2,
//! track B): where each technology sits in which folder, the folders' year
//! rows (`@1938 = 4` constants), and which technologies the screen shows.
//!
//! The screen shows a technology that has its own `<tech>_tree` grid box in
//! interface/countrytechtreeview.gui, and every technology reached from a
//! shown one by `path = { leads_to_tech = … }` within the same folder.

use march_gamepack::GameObject;
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::Path;

/// One technology: its places (folder, x, y) and the technologies its
/// paths lead to.
#[derive(Default)]
struct Tech {
    cells: Vec<(String, i64, i64)>,
    leads_to: Vec<String>,
}

pub(crate) struct Research {
    techs: BTreeMap<String, Tech>,
    /// Folder → year → row.
    rows: BTreeMap<String, BTreeMap<i64, i64>>,
    /// Technology → the folders it is shown in.
    visible: BTreeMap<String, BTreeSet<String>>,
}

fn block(value: &PdxValue) -> &[PdxNode] {
    match value {
        PdxValue::Block(nodes) => nodes,
        _ => &[],
    }
}

/// A number, or a script constant of the file (`@1938`).
fn number(value: &PdxValue, consts: &HashMap<String, i64>) -> Option<i64> {
    match value {
        PdxValue::Int(i) => Some(*i),
        PdxValue::Fixed(f) => Some(f.0 / 1000),
        PdxValue::Ident(s) => consts.get(s).copied().or_else(|| s.parse().ok()),
        _ => None,
    }
}

/// Every `name = "…_tree"` anywhere in the nodes: the technology it is for.
fn tree_boxes(nodes: &[PdxNode], out: &mut BTreeSet<String>) {
    for n in nodes {
        match &n.value {
            PdxValue::Block(inner) => tree_boxes(inner, out),
            PdxValue::Str(s) | PdxValue::Ident(s) if n.key.eq_ignore_ascii_case("name") => {
                if let Some(t) = s.strip_suffix("_tree") {
                    out.insert(t.to_owned());
                }
            }
            _ => {}
        }
    }
}

/// Reads common/technologies and the research screen's interface file.
pub(crate) fn read(install: &Path) -> Research {
    let mut techs: BTreeMap<String, Tech> = BTreeMap::new();
    // Folder → file → number of its technologies there.
    let mut counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut file_rows: BTreeMap<String, BTreeMap<i64, i64>> = BTreeMap::new();
    for path in super::game::files(&install.join("common/technologies"), "txt") {
        let Some(text) = super::game::read_text(&path) else {
            continue;
        };
        let file = path.to_string_lossy().into_owned();
        let (nodes, _) = march_pdx::reader::read_script_verbatim(
            text.trim_start_matches('\u{feff}'),
            march_diagnostics::FileId(0),
        );
        for root in nodes.iter().filter(|n| n.key == "technologies") {
            let mut consts = HashMap::new();
            for n in block(&root.value) {
                if let Some(name) = n.key.strip_prefix('@')
                    && let Some(v) = number(&n.value, &HashMap::new())
                {
                    consts.insert(n.key.clone(), v);
                    if let Ok(year) = name.parse::<i64>() {
                        file_rows.entry(file.clone()).or_default().insert(year, v);
                    }
                }
            }
            for t in block(&root.value) {
                if t.key.starts_with('@') || !matches!(t.value, PdxValue::Block(_)) {
                    continue;
                }
                let tech = techs.entry(t.key.clone()).or_default();
                for e in block(&t.value) {
                    match e.key.as_str() {
                        "folder" => {
                            let body = block(&e.value);
                            let name = body.iter().find(|n| n.key == "name").and_then(|n| match &n
                                .value
                            {
                                PdxValue::Ident(s) | PdxValue::Str(s) => Some(s.clone()),
                                _ => None,
                            });
                            let pos = body
                                .iter()
                                .find(|n| n.key == "position")
                                .map(|n| block(&n.value))
                                .unwrap_or_default();
                            let coord = |k: &str| {
                                pos.iter()
                                    .find(|n| n.key == k)
                                    .and_then(|n| number(&n.value, &consts))
                                    .unwrap_or(0)
                            };
                            if let Some(name) = name {
                                *counts
                                    .entry(name.clone())
                                    .or_default()
                                    .entry(file.clone())
                                    .or_default() += 1;
                                tech.cells.push((name, coord("x"), coord("y")));
                            }
                        }
                        "path" => {
                            for p in block(&e.value).iter().filter(|n| n.key == "leads_to_tech") {
                                if let PdxValue::Ident(s) | PdxValue::Str(s) = &p.value {
                                    tech.leads_to.push(s.clone());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    // A folder's rows: those of the file holding most of its technologies.
    let rows = counts
        .iter()
        .filter_map(|(folder, files)| {
            let (file, _) = files
                .iter()
                .max_by_key(|(f, n)| (**n, std::cmp::Reverse(*f)))?;
            Some((folder.clone(), file_rows.get(file).cloned()?))
        })
        .collect();
    let mut roots = BTreeSet::new();
    if let Some(text) = super::game::read_text(&install.join("interface/countrytechtreeview.gui")) {
        let (nodes, _) = march_pdx::reader::read_script(&text, march_diagnostics::FileId(0));
        tree_boxes(&nodes, &mut roots);
    }
    let mut visible: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut queue: VecDeque<(String, String)> = VecDeque::new();
    for r in &roots {
        for (folder, _, _) in techs.get(r).map(|t| t.cells.as_slice()).unwrap_or_default() {
            queue.push_back((r.clone(), folder.clone()));
        }
    }
    while let Some((t, folder)) = queue.pop_front() {
        if !visible.entry(t.clone()).or_default().insert(folder.clone()) {
            continue;
        }
        for next in techs
            .get(&t)
            .map(|t| t.leads_to.as_slice())
            .unwrap_or_default()
        {
            let in_folder = techs
                .get(next)
                .is_some_and(|n| n.cells.iter().any(|(f, _, _)| *f == folder));
            if in_folder {
                queue.push_back((next.clone(), folder.clone()));
            }
        }
    }
    Research {
        techs,
        rows,
        visible,
    }
}

impl Research {
    /// Technologies get `cells` (`infantry_folder:0:2`, one per folder
    /// they are drawn in, space-separated).
    pub(crate) fn annotate(&self, techs: &mut [GameObject]) {
        for o in techs {
            if let Some(t) = self.techs.get(&o.id).filter(|t| !t.cells.is_empty()) {
                let cells: Vec<String> = t
                    .cells
                    .iter()
                    .map(|(f, x, y)| format!("{f}:{x}:{y}"))
                    .collect();
                o.props.insert("cells".into(), cells.join(" "));
            }
        }
    }

    /// `technology_folders` of common/technology_tags, with `rows`
    /// (`1936:2 1938:4`) where the folder has year rows.
    pub(crate) fn folders(&self, install: &Path) -> Vec<GameObject> {
        let mut out: Vec<GameObject> = Vec::new();
        for path in super::game::files(&install.join("common/technology_tags"), "txt") {
            for node in super::game::script(&path) {
                if node.key != "technology_folders" {
                    continue;
                }
                for f in block(&node.value) {
                    if f.key.is_empty() || out.iter().any(|o| o.id == f.key) {
                        continue;
                    }
                    let mut props = BTreeMap::new();
                    if let Some(rows) = self.rows.get(&f.key) {
                        let text: Vec<String> =
                            rows.iter().map(|(y, r)| format!("{y}:{r}")).collect();
                        props.insert("rows".into(), text.join(" "));
                    }
                    out.push(GameObject {
                        id: f.key.clone(),
                        name: f.key.clone(),
                        props,
                    });
                }
            }
        }
        out
    }

    /// The shown technologies, with `folders` (space-separated).
    pub(crate) fn visible_objects(&self) -> Vec<GameObject> {
        self.visible
            .iter()
            .map(|(id, folders)| GameObject {
                id: id.clone(),
                name: id.clone(),
                props: BTreeMap::from([(
                    "folders".to_owned(),
                    folders.iter().cloned().collect::<Vec<_>>().join(" "),
                )]),
            })
            .collect()
    }
}
