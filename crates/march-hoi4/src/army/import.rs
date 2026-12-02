//! "Edit the army": the game's army of a country as MARCH `army { … }`
//! text, read for a player with every DLC (spec §2 option A, §7). Lossless:
//! building the text gives OOB files that read back to the same
//! [`ArmyStart`] (see `read`).

use march_gamepack::start::{ArmyStart, Date, DlcSet, StartData};
use march_pdx::PdxNode;
use std::fmt::Write as _;
use std::path::Path;

/// MARCH text of the army country `country` (its parsed history file)
/// starts with at `at`, for a player with every DLC the pack knows
/// (`start.dlcs()`), read through [`StartData::read_country`]. `None` when
/// the history file registers no army. The text is an `army { … }` block
/// to put inside the country's `setup`.
pub fn import_army(start: &dyn StartData, country: &[PdxNode], at: Date) -> Option<String> {
    let all = DlcSet::all(&start.dlcs());
    let army = start.read_country(country, at, &all).army?;
    Some(render_army(&army))
}

/// [`import_army`] straight from an install: country `tag`'s history file
/// and OOB files, every DLC of `dlc_metadata`.
pub fn import_army_from_install(install: &Path, tag: &str, at: Date) -> Option<String> {
    let all = DlcSet::all(&super::read::known_dlcs(install));
    import_army_for(install, tag, at, &all)
}

/// [`import_army_from_install`] for a player who owns exactly the DLC in
/// `dlc` ("also keep an army for players without them").
pub fn import_army_for(install: &Path, tag: &str, at: Date, dlc: &DlcSet) -> Option<String> {
    let path = super::read::country_file(install, tag)?;
    let text = crate::game::read_text(&path)?;
    let nodes = march_pdx::reader::read_script(&text, march_diagnostics::FileId(0)).0;
    let army = super::read::read_army_start(install, tag, &nodes, at, dlc)?;
    Some(render_army(&army))
}

/// A MARCH string literal.
pub fn string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A `paradox { … }` block (`${` escaped), indented by `indent`.
fn raw(text: &str, indent: &str) -> String {
    let text = text.replace("${", "\\${");
    let mut out = format!("{indent}paradox {{\n");
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let _ = writeln!(out, "{indent}    {line}");
    }
    let _ = writeln!(out, "{indent}}}");
    out
}

/// `0.52` → `52%` (one decimal at most, as the language takes).
fn percent(f: f64) -> String {
    let p = (f * 1000.0).round() / 10.0;
    if p.fract() == 0.0 {
        format!("{}%", p as i64)
    } else {
        format!("{p}%")
    }
}

/// An identifier for a template from its game name, unique among `taken`.
fn template_key(game_name: &str, taken: &mut Vec<String>) -> String {
    let base = crate::game::pascal_name(game_name).unwrap_or_else(|| "Template".to_string());
    let mut key = base.clone();
    let mut n = 2;
    while taken.contains(&key) {
        key = format!("{base}{n}");
        n += 1;
    }
    taken.push(key.clone());
    key
}

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next()
        .is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
        && c.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// An `Ident` field value; ids the language can't write bare are quoted
/// (they then fail to check, which is better than a wrong value).
fn ident(s: &str) -> String {
    if is_ident(s) {
        s.to_string()
    } else {
        string(s)
    }
}

fn list(items: &[String]) -> String {
    items
        .iter()
        .map(|i| ident(i))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders an army as MARCH text.
pub fn render_army(army: &ArmyStart) -> String {
    let mut out = String::from("army {\n");
    let mut taken = Vec::new();
    let mut keys: Vec<(String, String)> = Vec::new();
    for t in &army.templates {
        let key = template_key(&t.name, &mut taken);
        keys.push((t.name.clone(), key.clone()));
        let _ = writeln!(out, "    template {key} {{");
        if t.name != key {
            let _ = writeln!(out, "        name = {}", string(&t.name));
        }
        let columns: Vec<String> = t
            .regiments
            .iter()
            .map(|c| format!("[{}]", list(c)))
            .collect();
        let _ = writeln!(out, "        regiments = [{}]", columns.join(", "));
        if !t.support.is_empty() {
            let _ = writeln!(out, "        support = [{}]", list(&t.support));
        }
        if let Some(g) = &t.names_group {
            let _ = writeln!(out, "        namesGroup = {}", ident(g));
        }
        if !t.verbatim.is_empty() {
            out.push_str(&raw(&t.verbatim.join("\n"), "        "));
        }
        out.push_str("    }\n");
    }
    for v in &army.verbatim {
        out.push_str(&raw(v, "    "));
    }
    for d in &army.divisions {
        let header = match &d.name {
            Some(n) => format!("division {}", string(n)),
            None => "division".to_string(),
        };
        let template = keys
            .iter()
            .find(|(g, _)| *g == d.template)
            .map(|(_, k)| k.clone())
            .unwrap_or_else(|| ident(&d.template));
        let mut fields = vec![
            format!("template = {template}"),
            format!("at = Province({})", d.province),
        ];
        if let Some(e) = d.experience {
            fields.push(format!("experience = {}", percent(e)));
        }
        if let Some(e) = d.equipment {
            fields.push(format!("equipment = {}", percent(e)));
        }
        if let Some(m) = d.manpower {
            fields.push(format!("manpower = {}", percent(m)));
        }
        if let Some(o) = d.name_order {
            fields.push(format!("nameOrder = {o}"));
        }
        if d.verbatim.is_empty() {
            let _ = writeln!(out, "    {header} {{ {} }}", fields.join("; "));
        } else {
            let _ = writeln!(out, "    {header} {{");
            for f in fields {
                let _ = writeln!(out, "        {f}");
            }
            out.push_str(&raw(&d.verbatim.join("\n"), "        "));
            out.push_str("    }\n");
        }
    }
    for w in &army.air_wings {
        let mut fields = vec![
            format!("at = State({})", w.state),
            format!("equipment = {}", ident(&w.equipment)),
            format!("amount = {}", w.amount),
        ];
        if let Some(c) = &w.creator {
            fields.push(format!("creator = {}", ident(c)));
        }
        if let Some(d) = &w.design {
            fields.push(format!("design = {}", string(d)));
        }
        if let Some(n) = &w.name {
            fields.push(format!("name = {}", string(n)));
        }
        if let Some(o) = &w.owner {
            fields.push(format!("owner = {}", ident(o)));
        }
        if w.ace.is_none() && w.verbatim.is_empty() {
            let _ = writeln!(out, "    airWing {{ {} }}", fields.join("; "));
        } else {
            out.push_str("    airWing {\n");
            for f in fields {
                let _ = writeln!(out, "        {f}");
            }
            if let Some(ace) = &w.ace {
                out.push_str("        ace {\n");
                out.push_str(&raw(ace, "            "));
                out.push_str("        }\n");
            }
            if !w.verbatim.is_empty() {
                out.push_str(&raw(&w.verbatim.join("\n"), "        "));
            }
            out.push_str("    }\n");
        }
    }
    for p in &army.production {
        let mut fields = vec![
            format!("equipment = {}", ident(&p.equipment)),
            format!("factories = {}", p.factories),
        ];
        if let Some(pr) = p.progress {
            fields.push(format!("progress = {}", percent(pr)));
        }
        if let Some(e) = p.efficiency {
            fields.push(format!("efficiency = {e}"));
        }
        if let Some(c) = &p.creator {
            fields.push(format!("creator = {}", ident(c)));
        }
        if let Some(v) = &p.variant {
            fields.push(format!("design = {}", string(v)));
        }
        if let Some(m) = &p.manufacturer {
            fields.push(format!("manufacturer = {}", ident(m)));
        }
        if let Some(a) = p.amount {
            fields.push(format!("amount = {a}"));
        }
        if let Some(n) = &p.name {
            fields.push(format!("name = {}", string(n)));
        }
        if p.verbatim.is_empty() {
            let _ = writeln!(out, "    production {{ {} }}", fields.join("; "));
        } else {
            out.push_str("    production {\n");
            for f in fields {
                let _ = writeln!(out, "        {f}");
            }
            out.push_str(&raw(&p.verbatim.join("\n"), "        "));
            out.push_str("    }\n");
        }
    }
    out.push_str("}\n");
    out
}
