//! Approximate division numbers for the template designer, from the game's
//! sub-unit definitions and the equipment the country starts with. See the
//! crate docs for the formula; the game also applies technologies'
//! bonuses, doctrines, spirits and support-company multipliers, which are
//! left out on purpose (exact numbers are a non-goal, spec §3).

use march_gamepack::army::{ArmyCatalog, EquipmentDef};
use march_gamepack::start::TemplateStart;
use std::collections::BTreeSet;

/// Numbers of one template.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stats {
    pub combat_width: f64,
    /// Battalions in the regiment columns.
    pub battalions: usize,
    /// Support companies.
    pub companies: usize,
    pub soft_attack: f64,
    pub hard_attack: f64,
    pub defense: f64,
    pub breakthrough: f64,
    pub organisation: f64,
    /// km/h; `None` when no equipment sets one.
    pub speed: Option<f64>,
    /// Production cost (IC) of the full equipment.
    pub cost: f64,
    pub manpower: f64,
    /// Sub-unit ids the catalog doesn't know (counted, add nothing).
    pub unknown: Vec<String>,
}

/// Which equipment a country has: the starting technologies' unlocks, else
/// the newest made by the start year.
#[derive(Debug, Clone, Default)]
pub struct Arsenal {
    unlocked: Option<BTreeSet<String>>,
    year: u16,
}

impl Arsenal {
    /// `research`: the country's starting technologies (`None` when unknown);
    /// `year`: the start year.
    pub fn new(catalog: &ArmyCatalog, research: Option<&[String]>, year: u16) -> Arsenal {
        let unlocked = research.map(|techs| {
            techs
                .iter()
                .filter_map(|t| catalog.tech_equipment.get(t))
                .flatten()
                .cloned()
                .collect()
        });
        Arsenal { unlocked, year }
    }

    /// The equipment used for `archetype`.
    pub fn equipment<'a>(
        &self,
        catalog: &'a ArmyCatalog,
        archetype: &'a str,
    ) -> Option<&'a EquipmentDef> {
        let newest = |it: &mut dyn Iterator<Item = &'a EquipmentDef>| {
            it.max_by(|a, b| a.year.cmp(&b.year).then_with(|| a.id.cmp(&b.id)))
        };
        if let Some(set) = &self.unlocked
            && let Some(e) =
                newest(&mut catalog.variants(archetype).filter(|e| set.contains(&e.id)))
        {
            return Some(e);
        }
        newest(
            &mut catalog
                .variants(archetype)
                .filter(|e| e.year.is_none_or(|y| y <= self.year)),
        )
        .or_else(|| catalog.equipment(archetype))
        .or_else(|| catalog.variants(archetype).min_by_key(|e| e.year))
    }
}

/// The numbers of `t`.
pub fn compute(t: &TemplateStart, catalog: &ArmyCatalog, arsenal: &Arsenal) -> Stats {
    let mut s = Stats {
        battalions: t.regiments.iter().map(Vec::len).sum(),
        companies: t.support.len(),
        ..Default::default()
    };
    let mut org = Vec::new();
    for id in t.regiments.iter().flatten().chain(&t.support) {
        let Some(u) = catalog.sub_unit(id) else {
            s.unknown.push(id.clone());
            continue;
        };
        s.combat_width += u.combat_width;
        s.manpower += u.manpower;
        org.push(u.max_organisation);
        let mut speed: Option<f64> = None;
        for (archetype, amount) in &u.need {
            let Some(e) = arsenal.equipment(catalog, archetype) else {
                continue;
            };
            s.soft_attack += e.stat("soft_attack");
            s.hard_attack += e.stat("hard_attack");
            s.defense += e.stat("defense");
            s.breakthrough += e.stat("breakthrough");
            s.cost += amount * e.stat("build_cost_ic");
            let v = e.stat("maximum_speed");
            if v > 0.0 {
                speed = Some(speed.map_or(v, |s: f64| s.min(v)));
            }
        }
        // The sub-unit's own `maximum_speed` is a factor the game applies
        // in ways not modelled here; the equipment's speed is what the
        // game shows for a plain template (infantry: 4 km/h).
        if let Some(v) = speed {
            s.speed = Some(s.speed.map_or(v, |x| x.min(v)));
        }
    }
    if !org.is_empty() {
        s.organisation = org.iter().sum::<f64>() / org.len() as f64;
    }
    s
}

/// The combat width of `t` alone (`None`: no catalog).
pub fn width(t: &TemplateStart, catalog: Option<&ArmyCatalog>) -> Option<f64> {
    let c = catalog?;
    Some(
        t.regiments
            .iter()
            .flatten()
            .chain(&t.support)
            .filter_map(|id| c.sub_unit(id))
            .map(|u| u.combat_width)
            .sum(),
    )
}

/// `21`, `20.5`.
pub fn number(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use march_gamepack::army::SubUnitDef;
    use std::collections::BTreeMap;

    fn eq(id: &str, arch: Option<&str>, year: u16, stats: &[(&str, f64)]) -> EquipmentDef {
        EquipmentDef {
            id: id.into(),
            name: id.into(),
            archetype: arch.map(Into::into),
            is_archetype: arch.is_none(),
            year: Some(year),
            stats: stats.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        }
    }

    pub fn catalog() -> ArmyCatalog {
        let unit =
            |id: &str, width: f64, org: f64, need: &[(&str, f64)], support: bool| SubUnitDef {
                id: id.into(),
                name: id.into(),
                group: if support { "support" } else { "infantry" }.into(),
                support,
                combat_width: width,
                max_organisation: org,
                manpower: 1000.0,
                need: need.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
                ..Default::default()
            };
        let base = [
            ("soft_attack", 3.0),
            ("defense", 20.0),
            ("maximum_speed", 4.0),
            ("build_cost_ic", 0.5),
        ];
        let mut c = ArmyCatalog {
            sub_units: vec![
                unit("foot", 2.0, 60.0, &[("rifle", 100.0)], false),
                unit("guns", 3.0, 0.0, &[("cannon", 10.0)], false),
                unit("diggers", 0.0, 30.0, &[("rifle", 10.0)], true),
            ],
            equipment: vec![
                eq("rifle", None, 1918, &base),
                eq(
                    "rifle_0",
                    Some("rifle"),
                    1918,
                    &[
                        ("soft_attack", 3.0),
                        ("defense", 20.0),
                        ("maximum_speed", 4.0),
                        ("build_cost_ic", 0.5),
                    ],
                ),
                eq(
                    "rifle_1",
                    Some("rifle"),
                    1936,
                    &[
                        ("soft_attack", 6.0),
                        ("hard_attack", 1.0),
                        ("defense", 22.0),
                        ("breakthrough", 3.0),
                        ("maximum_speed", 4.0),
                        ("build_cost_ic", 0.5),
                    ],
                ),
                eq(
                    "rifle_2",
                    Some("rifle"),
                    1939,
                    &[("soft_attack", 9.0), ("maximum_speed", 4.0)],
                ),
                eq(
                    "cannon_1",
                    Some("cannon"),
                    1934,
                    &[
                        ("soft_attack", 25.0),
                        ("breakthrough", 6.0),
                        ("maximum_speed", 2.0),
                        ("build_cost_ic", 3.5),
                    ],
                ),
            ],
            tech_equipment: BTreeMap::from([
                ("old_rifles".to_owned(), vec!["rifle_0".to_owned()]),
                ("new_rifles".to_owned(), vec!["rifle_1".to_owned()]),
            ]),
        };
        c.sort();
        c
    }

    fn template() -> TemplateStart {
        TemplateStart {
            name: "T".into(),
            regiments: vec![
                vec!["foot".into(); 3],
                vec!["foot".into(); 3],
                vec!["guns".into()],
            ],
            support: vec!["diggers".into(), "mystery".into()],
            names_group: None,
            verbatim: vec![],
        }
    }

    #[test]
    fn equipment_by_research_else_year() {
        let c = catalog();
        let a = Arsenal::new(&c, Some(&["old_rifles".into()]), 1936);
        assert_eq!(a.equipment(&c, "rifle").unwrap().id, "rifle_0");
        let a = Arsenal::new(&c, Some(&["new_rifles".into(), "old_rifles".into()]), 1936);
        assert_eq!(a.equipment(&c, "rifle").unwrap().id, "rifle_1");
        let a = Arsenal::new(&c, None, 1936);
        assert_eq!(
            a.equipment(&c, "rifle").unwrap().id,
            "rifle_1",
            "newest by 1936"
        );
        let a = Arsenal::new(&c, Some(&[]), 1936);
        assert_eq!(a.equipment(&c, "cannon").unwrap().id, "cannon_1", "by year");
        assert!(a.equipment(&c, "nothing").is_none());
    }

    #[test]
    fn template_numbers() {
        let c = catalog();
        let a = Arsenal::new(&c, None, 1936);
        let s = compute(&template(), &c, &a);
        assert_eq!(s.combat_width, 15.0);
        assert_eq!(s.battalions, 7);
        assert_eq!(s.companies, 2);
        assert_eq!(s.unknown, ["mystery"]);
        // 6 foot × 6 + guns 25 + diggers 6.
        assert_eq!(s.soft_attack, 67.0);
        assert_eq!(s.hard_attack, 7.0);
        assert_eq!(s.defense, 7.0 * 22.0);
        assert_eq!(s.breakthrough, 7.0 * 3.0 + 6.0);
        // (6 × 60 + 0 + 30) / 8
        assert!((s.organisation - 390.0 / 8.0).abs() < 1e-9);
        assert_eq!(s.speed, Some(2.0), "the slowest");
        // 6 × 100 × 0.5 + 10 × 3.5 + 10 × 0.5
        assert_eq!(s.cost, 300.0 + 35.0 + 5.0);
        assert_eq!(width(&template(), Some(&c)), Some(15.0));
        assert_eq!(width(&template(), None), None);
        assert_eq!(number(20.5), "20.5");
        assert_eq!(number(21.0), "21");
    }
}
