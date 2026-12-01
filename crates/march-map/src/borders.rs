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
    fn is_water(&self, p: ProvinceId) -> bool {
        self.province(p).is_none_or(|p| p.kind().is_water())
    }

    /// What the boundary between two provinces separates.
    pub fn border_kind(&self, a: ProvinceId, b: ProvinceId) -> BorderKind {
        if self.is_water(a) != self.is_water(b) {
            BorderKind::Coast
        } else if self.owner_of(a) != self.owner_of(b) {
            BorderKind::Country
        } else if self.state_of(a) != self.state_of(b) {
            BorderKind::State
        } else {
            BorderKind::Province
        }
    }

    /// Every boundary between two provinces, sorted by province pair.
    pub fn borders(&self) -> Vec<Border> {
        let mut out = Vec::with_capacity(self.edges.len());
        let mut last: Option<(ProvinceId, ProvinceId, BorderKind)> = None;
        for e in &self.edges {
            let kind = match last {
                Some((a, b, k)) if (a, b) == (e.a, e.b) => k,
                _ => {
                    let k = self.border_kind(e.a, e.b);
                    last = Some((e.a, e.b, k));
                    k
                }
            };
            out.push(Border {
                a: e.a,
                b: e.b,
                segment: e.segment,
                kind,
            });
        }
        out
    }

    /// Segments with exactly one side in the set `inside` says.
    fn outline(&self, inside: impl Fn(ProvinceId) -> bool) -> Vec<crate::Segment> {
        self.edges
            .iter()
            .filter(|e| inside(e.a) != inside(e.b))
            .map(|e| e.segment)
            .collect()
    }

    /// The outline of a state (boundaries with any other province; the edge
    /// of the map is not included).
    pub fn state_outline(&self, id: StateId) -> Vec<Segment> {
        if self.state(id).is_none() {
            return Vec::new();
        }
        self.outline(|p| self.state_of(p) == Some(id))
    }

    /// The outline of every state `tag` owns.
    pub fn country_outline(&self, tag: &str) -> Vec<Segment> {
        self.outline(|p| self.owner_of(p) == Some(tag))
    }
}
