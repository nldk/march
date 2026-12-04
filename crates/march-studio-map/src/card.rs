//! What the hover card says about a province: built as plain data (so it
//! is testable) and drawn by the view.

use crate::modes::{self, MapMode};
use crate::scene::Scene;
use egui::Color32;
use march_map::ProvinceId;

#[derive(Debug, Clone, PartialEq)]
pub struct HoverCard {
    /// `State 6 · Flanders`, or the province for water / stateless land.
    pub title: String,
    /// Owner name and tag, with its colour.
    pub owner: Option<(String, Color32)>,
    /// Label → value lines.
    pub rows: Vec<(String, String)>,
    /// The mode's own line.
    pub detail: Option<String>,
}

/// Building names as the game writes them, made readable
/// (`arms_factory` → `arms factory`).
pub fn readable(key: &str) -> String {
    key.replace('_', " ")
}

fn amount(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 10_000 {
        format!("{}k", n / 1000)
    } else {
        n.to_string()
    }
}

pub fn hover_card(scene: &Scene, mode: MapMode, province: ProvinceId) -> Option<HoverCard> {
    let map = &*scene.map;
    let p = map.province(province)?;
    let kind = if p.kind().is_water() {
        match p.kind() {
            march_map::ProvinceKind::Lake => "Lake",
            _ => "Sea",
        }
    } else {
        "Land"
    };
    let mut prov_line = format!(
        "{province} · {}",
        readable(scene.layered().terrain(province).unwrap_or(&p.def.terrain))
    );
    if p.coastal && !p.kind().is_water() {
        prov_line.push_str(" · coastal");
    }
    let mut rows = Vec::new();
    let state = scene
        .layered()
        .state_of(province)
        .and_then(|s| scene.layered().state(s));
    let title = match state {
        Some(s) => format!("State {} · {}", s.id, s.name),
        None => format!("{kind} province {province}"),
    };
    let mut owner = None;
    if let Some(s) = state {
        if let Some(tag) = &s.owner {
            let (name, color) = map.country(tag).map_or((tag.clone(), Color32::GRAY), |c| {
                (
                    c.name.clone(),
                    Color32::from_rgb(c.color[0], c.color[1], c.color[2]),
                )
            });
            owner = Some((format!("{name} ({tag})"), color));
        }
        if let Some(c) = &s.controller
            && Some(c) != s.owner.as_ref()
        {
            let name = map.country(c).map_or(c.clone(), |x| x.name.clone());
            rows.push(("Controller".into(), format!("{name} ({c})")));
        }
        if !s.cores.is_empty() {
            rows.push(("Cores".into(), s.cores.join(", ")));
        }
        if !s.claims.is_empty() {
            rows.push(("Claims".into(), s.claims.join(", ")));
        }
        let mut cat = s.category.as_deref().map(readable).unwrap_or_default();
        if s.manpower > 0 {
            if !cat.is_empty() {
                cat.push_str(" · ");
            }
            cat.push_str(&format!("{} manpower", amount(s.manpower)));
        }
        if !cat.is_empty() {
            rows.push(("Category".into(), cat));
        }
        if !s.buildings.is_empty() {
            let b: Vec<String> = s
                .buildings
                .iter()
                .map(|(k, v)| format!("{} {v}", readable(k)))
                .collect();
            rows.push(("Buildings".into(), b.join(" · ")));
        }
        if let Some(pb) = s.province_buildings.get(&province)
            && !pb.is_empty()
        {
            let b: Vec<String> = pb
                .iter()
                .map(|(k, v)| format!("{} {v}", readable(k)))
                .collect();
            rows.push(("Here".into(), b.join(" · ")));
        }
        if let Some((_, vp)) = s.victory_points.iter().find(|(p, _)| *p == province) {
            rows.push(("Victory points".into(), format!("{vp}")));
        }
    }
    rows.push(("Province".into(), prov_line));
    Some(HoverCard {
        title,
        owner,
        rows,
        detail: modes::detail(scene, mode, province),
    })
}
