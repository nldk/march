//! The searchable, grouped "+ add" menu of a condition or effect list,
//! built from pack data for the list's scope.

use super::lexicon::{call_label, humanize, property_label};
use super::rows::Mode;
use super::values::{default_value, kind_of_param, kind_of_property};
use march_gamepack::data::{CallDef, PackData, Sugar};
use std::collections::{BTreeMap, HashSet};

/// Group of structural entries (if/else, loops, groups, code); first.
pub const LOGIC_GROUP: &str = "Logic";
/// Group of entries without a pack group; last.
pub const OTHER_GROUP: &str = "Other";

/// What choosing an entry inserts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Template {
    /// One statement (effect lists) or condition (condition lists).
    Text(String),
    /// An empty code row the user types into.
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub label: String,
    /// The MARCH name (and game name) shown greyed.
    pub detail: String,
    /// Longer help (game name, description) for a tooltip.
    pub help: String,
    pub template: Template,
    /// Lower-case text searched by the filter.
    pub search: String,
    /// Has a hand-written label (shown first in its group).
    pub labelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    pub groups: Vec<(String, Vec<CatalogEntry>)>,
}

fn fits(scopes: &[String], scope: Option<&str>) -> bool {
    scope.is_none_or(|s| scopes.is_empty() || scopes.iter().any(|x| x == s))
}

/// `name(args)` with a default for each required parameter.
pub fn call_template(c: &CallDef, data: &PackData) -> String {
    let required: Vec<_> = c.params.iter().filter(|p| !p.optional).collect();
    let all_raw = c
        .params
        .iter()
        .all(|p| p.ty == march_gamepack::data::ParamType::Raw);
    if all_raw {
        return format!("{}()", c.march_name);
    }
    let args: Vec<String> = if required.len() == 1 && required[0].name == "value" {
        vec![default_value(&kind_of_param(required[0]), data)]
    } else {
        required
            .iter()
            .map(|p| {
                format!(
                    "{}: {}",
                    p.march_name(),
                    default_value(&kind_of_param(p), data)
                )
            })
            .collect()
    };
    format!("{}({})", c.march_name, args.join(", "))
}

fn entry(label: String, detail: String, template: Template, labelled: bool) -> CatalogEntry {
    let search = format!("{label} {detail}").to_lowercase();
    let help = String::new();
    CatalogEntry {
        label,
        detail,
        help,
        template,
        search,
        labelled,
    }
}

impl CatalogEntry {
    fn with_help(mut self, help: String) -> Self {
        self.help = help.trim_end_matches([' ', '—']).trim().to_owned();
        self
    }
}

impl Catalog {
    /// Entries for a list in `scope` (`None`: any scope).
    pub fn build(data: &PackData, scope: Option<&str>, mode: Mode) -> Catalog {
        if mode == Mode::Modifier {
            return Catalog::modifiers(data);
        }
        let mut groups: BTreeMap<String, Vec<CatalogEntry>> = BTreeMap::new();
        let mut push = |group: Option<&String>, e: CatalogEntry| {
            groups
                .entry(group.cloned().unwrap_or_else(|| OTHER_GROUP.into()))
                .or_default()
                .push(e);
        };
        let mut logic = Vec::new();
        let mut seen_props = HashSet::new();
        for p in data
            .properties
            .iter()
            .filter(|p| fits(std::slice::from_ref(&p.scope), scope))
        {
            if !seen_props.insert(p.name.clone()) {
                continue;
            }
            let kind = kind_of_property(p, data);
            let dv = default_value(&kind, data);
            let label = property_label(p);
            let detail = p.name.clone();
            let has = |s: Sugar| p.kinds.contains(&s);
            let template = match mode {
                Mode::Effect if has(Sugar::AddAssign) => format!("{} += {dv}", p.name),
                Mode::Effect if has(Sugar::Assign) => format!("{} = {dv}", p.name),
                Mode::Trigger if has(Sugar::Compare) => format!("{} > {dv}", p.name),
                Mode::Trigger if has(Sugar::BoolProperty) => p.name.clone(),
                Mode::Trigger if has(Sugar::Equals) => format!("{} == {dv}", p.name),
                _ => continue,
            };
            push(
                p.group.as_ref(),
                entry(label, detail, Template::Text(template), p.label.is_some()).with_help(
                    [p.effect.as_deref(), p.trigger.as_deref()]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · "),
                ),
            );
        }
        let calls = match mode {
            Mode::Effect | Mode::Modifier => &data.effects,
            Mode::Trigger => &data.triggers,
        };
        let mut seen_calls = HashSet::new();
        for c in calls.iter().filter(|c| fits(&c.scopes, scope)) {
            if !seen_calls.insert(c.march_name.clone()) {
                continue;
            }
            push(
                c.group.as_ref(),
                entry(
                    call_label(c),
                    c.march_name.clone(),
                    Template::Text(call_template(c, data)),
                    c.label.is_some(),
                )
                .with_help(format!(
                    "{} — {}",
                    c.game_name,
                    c.description.lines().next().unwrap_or_default()
                )),
            );
        }
        if mode == Mode::Trigger {
            for v in data
                .values
                .iter()
                .filter(|v| v.ty.is_some() && fits(&v.scopes, scope))
                .filter(|v| !seen_props.contains(&v.march_name))
            {
                push(
                    None,
                    entry(
                        humanize(&v.march_name),
                        format!("{} · {}", v.march_name, v.game_name),
                        Template::Text(format!("{} > 1", v.march_name)),
                        false,
                    ),
                );
            }
        }
        // Structure.
        match mode {
            Mode::Modifier => {}
            Mode::Effect => {
                logic.push(entry(
                    "If / else".into(),
                    "if (…) { }".into(),
                    Template::Text("if (true) {}".into()),
                    true,
                ));
                for it in data
                    .iterators
                    .iter()
                    .filter(|i| fits(std::slice::from_ref(&i.from_scope), scope))
                {
                    let var = it
                        .to_scope
                        .chars()
                        .next()
                        .map(|c| c.to_lowercase().to_string())
                        .unwrap_or_else(|| "x".into());
                    let label = it.label.clone().unwrap_or_else(|| humanize(&it.march_name));
                    logic.push(entry(
                        format!("For each: {label}"),
                        format!("for ({var} in {}) {{ }}", it.march_name),
                        Template::Text(format!("for ({var} in {}) {{}}", it.march_name)),
                        true,
                    ));
                }
            }
            Mode::Trigger => {
                logic.push(entry(
                    "Any of (or)".into(),
                    "(a || b)".into(),
                    Template::Text("(true || true)".into()),
                    true,
                ));
                logic.push(entry(
                    "All of (and)".into(),
                    "(a && b)".into(),
                    Template::Text("(true && true)".into()),
                    true,
                ));
                logic.push(entry(
                    "Not".into(),
                    "!(…)".into(),
                    Template::Text("!(true)".into()),
                    true,
                ));
            }
        }
        logic.push(entry(
            "MARCH code".into(),
            "anything the rows cannot show".into(),
            Template::Code,
            true,
        ));
        let mut out = vec![(LOGIC_GROUP.to_owned(), logic)];
        let other = groups.remove(OTHER_GROUP);
        for (name, mut entries) in groups {
            entries.sort_by(|a, b| b.labelled.cmp(&a.labelled).then(a.label.cmp(&b.label)));
            out.push((name, entries));
        }
        if let Some(mut o) = other {
            o.sort_by(|a, b| b.labelled.cmp(&a.labelled).then(a.label.cmp(&b.label)));
            out.push((OTHER_GROUP.into(), o));
        }
        Catalog { groups: out }
    }

    /// The modifiers of a modifier block, by the pack's groups.
    fn modifiers(data: &PackData) -> Catalog {
        let mut groups: BTreeMap<String, Vec<CatalogEntry>> = BTreeMap::new();
        for m in &data.modifiers {
            let kind = super::values::kind_of_modifier(m);
            let label = if m.label.is_empty() {
                humanize(&m.march_name)
            } else {
                m.label.clone()
            };
            let group = if m.group.is_empty() {
                OTHER_GROUP.to_owned()
            } else {
                m.group.clone()
            };
            let e = entry(
                label,
                m.march_name.clone(),
                Template::Text(format!("{} = {}", m.march_name, default_value(&kind, data))),
                !m.label.is_empty(),
            )
            .with_help(format!(
                "{} — {}",
                m.game_name,
                m.description.lines().next().unwrap_or_default()
            ));
            groups.entry(group).or_default().push(e);
        }
        let mut out = vec![(
            LOGIC_GROUP.to_owned(),
            vec![entry(
                "MARCH code".into(),
                "anything the rows cannot show".into(),
                Template::Code,
                true,
            )],
        )];
        let other = groups.remove(OTHER_GROUP);
        for (name, mut entries) in groups
            .into_iter()
            .chain(other.map(|o| (OTHER_GROUP.to_owned(), o)))
        {
            entries.sort_by(|a, b| b.labelled.cmp(&a.labelled).then(a.label.cmp(&b.label)));
            out.push((name, entries));
        }
        Catalog { groups: out }
    }

    /// Entries whose label or names contain every word of `query`.
    pub fn filter(&self, query: &str) -> Catalog {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        Catalog {
            groups: self
                .groups
                .iter()
                .map(|(g, es)| {
                    (
                        g.clone(),
                        es.iter()
                            .filter(|e| words.iter().all(|w| e.search.contains(w.as_str())))
                            .cloned()
                            .collect::<Vec<_>>(),
                    )
                })
                .filter(|(_, es)| !es.is_empty())
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.groups.iter().map(|(_, e)| e.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn find(&self, label: &str) -> Option<(&str, &CatalogEntry)> {
        self.groups.iter().find_map(|(g, es)| {
            es.iter()
                .find(|e| e.label == label)
                .map(|e| (g.as_str(), e))
        })
    }
}
