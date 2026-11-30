//! Tree previews: a game-agnostic model of a laid-out tree (nodes on a grid,
//! prerequisite and exclusion edges) and a renderer to one self-contained
//! HTML page with inline SVG (spec §10, contract 2 §6).
//!
//! A game pack builds a [`TreePreview`] from typed IR with the same layout it
//! uses for the generated script; [`render_html`] turns any number of them
//! into a page that needs nothing but a browser.

mod html;

pub use html::{BOX_H, BOX_W, UNIT_X, UNIT_Y, render_html};

/// One tree to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreePreview {
    pub title: String,
    pub nodes: Vec<PreviewNode>,
    pub edges: Vec<PreviewEdge>,
}

/// One box on the grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewNode {
    /// Unique within the tree; edges refer to it.
    pub id: String,
    /// Display text.
    pub label: String,
    /// Grid position in game units (the positions written to the game files).
    pub x: i32,
    pub y: i32,
    /// Icon (sprite) name, shown in the tooltip.
    pub icon: Option<String>,
    pub cost_days: i64,
    /// Extra hover text (e.g. a description); may be empty.
    pub tooltip: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewEdge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// `from` must be completed before `to`. Edges into the same `to` with
    /// the same `group` are alternatives (any one suffices: an OR group);
    /// different groups are all required.
    Prerequisite { group: usize },
    /// `from` and `to` exclude each other (undirected).
    Exclusive,
}
