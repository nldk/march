//! What a game's land units are made of (Studio part 4, the army editor):
//! the sub-units a division template can hold, the equipment they need and
//! which technology unlocks which equipment. Plain data, read by a pack
//! from the install ([`crate::visuals::Visuals::army_catalog`]); the
//! Studio's template designer draws and sums it.

use std::collections::BTreeMap;

/// One sub-unit (a battalion or a support company).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubUnitDef {
    /// The id written in templates (`infantry`).
    pub id: String,
    /// Display name (`Infantry`); the id when the game has none.
    pub name: String,
    /// Short label the game prints on the icon (`INF`).
    pub abbreviation: Option<String>,
    /// The game's group (`infantry`, `mobile`, `armor`, `combat_support`,
    /// `support`, …).
    pub group: String,
    /// A support company (goes in the support column).
    pub support: bool,
    /// The sprite of its designer icon.
    pub sprite: Option<String>,
    pub combat_width: f64,
    pub max_organisation: f64,
    pub max_strength: f64,
    pub manpower: f64,
    /// Its own `maximum_speed` value, when it sets one (a factor on its
    /// equipment's speed in the game).
    pub maximum_speed: Option<f64>,
    /// Equipment archetype → amount.
    pub need: Vec<(String, f64)>,
}

/// One piece of equipment (an archetype or a variant of it).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EquipmentDef {
    pub id: String,
    pub name: String,
    /// The archetype a variant belongs to (`None` for an archetype).
    pub archetype: Option<String>,
    pub is_archetype: bool,
    pub year: Option<u16>,
    /// Combat values (`soft_attack`, `hard_attack`, `defense`,
    /// `breakthrough`, `maximum_speed`, `build_cost_ic`, …) with the
    /// archetype's values under the variant's own.
    pub stats: BTreeMap<String, f64>,
}

impl EquipmentDef {
    pub fn stat(&self, key: &str) -> f64 {
        self.stats.get(key).copied().unwrap_or(0.0)
    }
}

/// A game's land sub-units and equipment.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArmyCatalog {
    /// Sorted by id.
    pub sub_units: Vec<SubUnitDef>,
    /// Sorted by id.
    pub equipment: Vec<EquipmentDef>,
    /// Technology id → equipment ids it unlocks.
    pub tech_equipment: BTreeMap<String, Vec<String>>,
}

impl ArmyCatalog {
    pub fn sub_unit(&self, id: &str) -> Option<&SubUnitDef> {
        self.sub_units
            .binary_search_by(|s| s.id.as_str().cmp(id))
            .ok()
            .map(|i| &self.sub_units[i])
    }

    pub fn equipment(&self, id: &str) -> Option<&EquipmentDef> {
        self.equipment
            .binary_search_by(|e| e.id.as_str().cmp(id))
            .ok()
            .map(|i| &self.equipment[i])
    }

    /// The variants of `archetype` (and the archetype itself last).
    pub fn variants<'a>(&'a self, archetype: &'a str) -> impl Iterator<Item = &'a EquipmentDef> {
        self.equipment
            .iter()
            .filter(move |e| e.archetype.as_deref() == Some(archetype))
    }

    /// Sorts both lists by id (the lookups need it).
    pub fn sort(&mut self) {
        self.sub_units.sort_by(|a, b| a.id.cmp(&b.id));
        self.equipment.sort_by(|a, b| a.id.cmp(&b.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_after_sort() {
        let mut c = ArmyCatalog {
            sub_units: vec![
                SubUnitDef {
                    id: "b".into(),
                    ..Default::default()
                },
                SubUnitDef {
                    id: "a".into(),
                    ..Default::default()
                },
            ],
            equipment: vec![
                EquipmentDef {
                    id: "gun_1".into(),
                    archetype: Some("gun".into()),
                    ..Default::default()
                },
                EquipmentDef {
                    id: "gun".into(),
                    is_archetype: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        c.sort();
        assert_eq!(c.sub_unit("a").unwrap().id, "a");
        assert!(c.sub_unit("c").is_none());
        assert_eq!(c.equipment("gun").unwrap().is_archetype, true);
        assert_eq!(c.variants("gun").count(), 1);
        assert_eq!(c.equipment("gun_1").unwrap().stat("soft_attack"), 0.0);
    }
}
