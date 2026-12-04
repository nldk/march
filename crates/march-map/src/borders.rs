//! Borders between provinces as line segments, classified by what they
//! separate. Province boundaries are computed once from the raster; their
//! kind is decided when asked, so state and owner edits need no recompute.

use crate::input::{ProvinceId, StateId};
use crate::map::Map;

/// An axis-aligned line on pixel corners: `(x, y)` is the top-left corner
/// of pixel `(x, y)`. Vertical when `x0 == x1`, else horizontal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Segment {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

/// What a border separates, weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BorderKind {
    /// Two provinces of one state (or two water provinces).
    Province,
    /// Two states of one owner.
    State,
    /// Land of different owners (or owned and unowned land).
    Country,
    /// Land and water.
    Coast,
}

/// A boundary run between provinces `a < b`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Edge {
    pub a: ProvinceId,
    pub b: ProvinceId,
    pub segment: Segment,
}

/// A border segment with the provinces on each side (`a < b`; 0 = pixels
/// of no province) and its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Border {
    pub a: ProvinceId,
    pub b: ProvinceId,
    pub segment: Segment,
    pub kind: BorderKind,
}

impl Map {
    /// What the boundary between two provinces separates.
    pub fn border_kind(&self, a: ProvinceId, b: ProvinceId) -> BorderKind {
        crate::Layered::new(self, None).border_kind(a, b)
    }

    /// Every boundary between two provinces, sorted by province pair.
    pub fn borders(&self) -> Vec<Border> {
        crate::Layered::new(self, None).borders()
    }

    /// Segments with exactly one side in the set `inside` says.
    pub(crate) fn outline(&self, inside: impl Fn(ProvinceId) -> bool) -> Vec<crate::Segment> {
        self.edges
            .iter()
            .filter(|e| inside(e.a) != inside(e.b))
            .map(|e| e.segment)
            .collect()
    }

    /// The outline of a set of provinces (boundaries between a province in
    /// it and one outside; the edge of the map is not included).
    pub fn provinces_outline(&self, provinces: &[ProvinceId]) -> Vec<Segment> {
        let set: std::collections::HashSet<ProvinceId> = provinces.iter().copied().collect();
        self.outline(|p| set.contains(&p))
    }

    /// The outline of a state (boundaries with any other province; the edge
    /// of the map is not included).
    pub fn state_outline(&self, id: StateId) -> Vec<Segment> {
        crate::Layered::new(self, None).state_outline(id)
    }

    /// The outline of every state `tag` owns.
    pub fn country_outline(&self, tag: &str) -> Vec<Segment> {
        crate::Layered::new(self, None).country_outline(tag)
    }
}
