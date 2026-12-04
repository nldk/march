//! Painting and picking states on the map (Studio part 4, the Map tab's
//! "Setup" mode): a [`MapOverlay`] that turns the pointer into state
//! gestures and draws markers, without knowing what the gestures mean.
//!
//! - With a brush ([`ToolState::brush`]): a primary click or drag collects
//!   the states under the pointer (the map does not pan; drag with another
//!   button to pan) and reports them as one [`ToolEvent::Paint`] when the
//!   button is released. Esc during a stroke cancels it; Esc otherwise
//!   reports [`ToolEvent::StopBrush`].
//! - Alt+click reports [`ToolEvent::PickOwner`] (use this state's owner as
//!   the brush), with or without a brush.
//! - Without a brush: Shift+click reports [`ToolEvent::Toggle`] (multi-
//!   selection), Shift+drag draws a box and reports [`ToolEvent::Boxed`]
//!   with the states whose label point is inside it.
//!
//! The host shares a [`SharedTool`] with the overlay: it sets the brush and
//! the marked states, reads the live stroke (to preview it) and takes the
//! events after the map was drawn.

use crate::camera::MapCamera;
use crate::labels;
use crate::pick::pick_drawn;
use crate::view::MapOverlay;
use egui::{Color32, Key, Modifiers, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use march_map::{Layered, Map, ProvinceId, StateId, StateOverride};
use std::sync::{Arc, Mutex};

/// What the user did with the tool, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolEvent {
    /// A brush stroke: the states painted, in order, each once.
    Paint(Vec<StateId>),
    /// Alt+click on a state: paint with its owner.
    PickOwner(StateId),
    /// Shift+click on a state: add it to or take it out of the selection.
    Toggle(StateId),
    /// Shift+drag: the states inside the box.
    Boxed(Vec<StateId>),
    /// Esc without a stroke: put the brush away.
    StopBrush,
}

/// What the host and the overlay share.
#[derive(Debug, Clone, Default)]
pub struct ToolState {
    /// A brush is picked: clicks and drags paint.
    pub brush: bool,
    /// The brush colour (a ring at the pointer while painting).
    pub brush_color: Option<Color32>,
    /// States drawn with a "changed" marker.
    pub marked: Vec<StateId>,
    /// Colour of the markers.
    pub marker_color: Option<Color32>,
    /// The stroke being painted (empty when none).
    pub stroke: Vec<StateId>,
    /// Gestures since the host last took them.
    pub events: Vec<ToolEvent>,
    /// The states as the host shows them (moved provinces, new states).
    pub over: Option<Arc<StateOverride>>,
    gesture: Option<Gesture>,
    last_pointer: Option<Pos2>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    Brush,
    /// Shift held: a click toggles, a drag draws a box from `from`.
    Select {
        from: Pos2,
        to: Pos2,
    },
    /// Alt held: a click picks the owner.
    Pick {
        at: Pos2,
    },
}

impl ToolState {
    pub fn take_events(&mut self) -> Vec<ToolEvent> {
        std::mem::take(&mut self.events)
    }

    /// The selection box being drawn, in screen points.
    pub fn selection_box(&self) -> Option<Rect> {
        match self.gesture {
            Some(Gesture::Select { from, to }) if from.distance(to) > 4.0 => {
                Some(Rect::from_two_pos(from, to))
            }
            _ => None,
        }
    }
}

pub type SharedTool = Arc<Mutex<ToolState>>;

/// The overlay; see the module docs.
pub struct StateTool {
    pub shared: SharedTool,
}

impl StateTool {
    pub fn new(shared: SharedTool) -> Self {
        StateTool { shared }
    }
}

/// The land state under a screen point.
fn state_at(
    map: Layered<'_>,
    camera: &MapCamera,
    rect: Rect,
    at: Pos2,
    ppp: f32,
) -> Option<StateId> {
    let w = camera.to_map(rect, at)?;
    let p: ProvinceId = pick_drawn(map.map, [w.x, w.y], camera.zoom, ppp)?;
    if map.map.province(p)?.kind().is_water() {
        return None;
    }
    map.state_of(p)
}

/// States whose label point is inside a screen box (any copy of the map).
pub fn states_in_box(map: Layered<'_>, camera: &MapCamera, rect: Rect, b: Rect) -> Vec<StateId> {
    let copies = camera.copies(rect);
    map.states()
        .filter(|s| {
            map.state_label(s.id).is_some_and(|[x, y]| {
                let w = pos2(x as f32 + 0.5, y as f32 + 0.5);
                copies
                    .iter()
                    .any(|dx| b.contains(camera.to_screen(rect, w + vec2(*dx, 0.0))))
            })
        })
        .map(|s| s.id)
        .collect()
}

impl MapOverlay for StateTool {
    fn paint(&mut self, painter: &egui::Painter, rect: Rect, camera: &MapCamera, map: &Map) {
        let st = self.shared.lock().expect("tool state");
        let copies = camera.copies(rect);
        let visible = rect.expand(12.0);
        // "Changed from the game": a small gold dot under the state's name
        // (on its label point when names are not shown).
        let color = st
            .marker_color
            .unwrap_or(Color32::from_rgb(0xe0, 0xb0, 0x40));
        let below = labels::state_alpha(camera.zoom) > 0.3;
        for &id in &st.marked {
            let Some([x, y]) = Layered::new(map, st.over.as_deref()).state_label(id) else {
                continue;
            };
            let w = pos2(x as f32 + 0.5, y as f32 + 0.5);
            for dx in &copies {
                let mut c = camera.to_screen(rect, w + vec2(*dx, 0.0));
                if below {
                    c.y += 13.0;
                }
                if !visible.contains(c) {
                    continue;
                }
                painter.circle(
                    c,
                    4.2,
                    color,
                    Stroke::new(1.4, Color32::from_rgb(40, 30, 16)),
                );
            }
        }
        if let Some(b) = st.selection_box() {
            let accent = color;
            painter.rect(
                b,
                2.0,
                accent.gamma_multiply(0.12),
                Stroke::new(1.5, accent),
                StrokeKind::Inside,
            );
        }
        if st.brush
            && let Some(p) = painter
                .ctx()
                .pointer_hover_pos()
                .filter(|p| rect.contains(*p))
        {
            let c = st.brush_color.unwrap_or(color);
            painter.circle(
                p,
                7.0,
                c.gamma_multiply(0.85),
                Stroke::new(1.5, Color32::WHITE),
            );
            painter.circle_stroke(p, 8.5, Stroke::new(1.0, Color32::from_black_alpha(160)));
        }
    }

    fn input(
        &mut self,
        resp: &egui::Response,
        rect: Rect,
        camera: &MapCamera,
        map: &Map,
        _hovered: Option<ProvinceId>,
    ) -> bool {
        let ctx = resp.ctx.clone();
        let mut st = self.shared.lock().expect("tool state");
        let over = st.over.clone();
        let map = Layered::new(map, over.as_deref());
        let (pressed, down, released, pos, mods) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.modifiers,
            )
        });
        let ppp = ctx.pixels_per_point();
        // Esc: cancel the stroke, else put the brush away (the map does not
        // also clear its selection).
        if (st.brush || !st.stroke.is_empty() || st.gesture.is_some())
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            if st.gesture.is_some() {
                st.gesture = None;
                st.stroke.clear();
            } else {
                st.events.push(ToolEvent::StopBrush);
            }
            return true;
        }
        if pressed
            && resp.contains_pointer()
            && let Some(p) = pos
        {
            st.gesture = Some(if mods.alt {
                Gesture::Pick { at: p }
            } else if mods.shift && !st.brush {
                Gesture::Select { from: p, to: p }
            } else if st.brush {
                Gesture::Brush
            } else {
                st.last_pointer = None;
                return false;
            });
            st.last_pointer = None;
            st.stroke.clear();
        }
        let Some(gesture) = st.gesture else {
            return false;
        };
        match gesture {
            Gesture::Brush => {
                if down && let Some(p) = pos {
                    // Sample the way from the last position, so a fast
                    // drag does not skip a state.
                    let from = st.last_pointer.unwrap_or(p);
                    let steps = (from.distance(p) / 4.0).ceil().max(1.0) as usize;
                    for k in 0..=steps {
                        let q = from + (p - from) * (k as f32 / steps as f32);
                        if let Some(s) = state_at(map, camera, rect, q, ppp)
                            && !st.stroke.contains(&s)
                        {
                            st.stroke.push(s);
                        }
                    }
                    st.last_pointer = Some(p);
                }
                if released || !down {
                    let stroke = std::mem::take(&mut st.stroke);
                    if !stroke.is_empty() {
                        st.events.push(ToolEvent::Paint(stroke));
                    }
                    st.gesture = None;
                    st.last_pointer = None;
                }
            }
            Gesture::Select { from, .. } => {
                let to = pos.unwrap_or(from);
                st.gesture = Some(Gesture::Select { from, to });
                if released || !down {
                    st.gesture = None;
                    if from.distance(to) > 4.0 {
                        let b = Rect::from_two_pos(from, to);
                        st.events
                            .push(ToolEvent::Boxed(states_in_box(map, camera, rect, b)));
                    } else if let Some(s) = state_at(map, camera, rect, from, ppp) {
                        st.events.push(ToolEvent::Toggle(s));
                    }
                }
            }
            Gesture::Pick { at } => {
                if released || !down {
                    st.gesture = None;
                    let still = pos.is_none_or(|p| p.distance(at) < 6.0);
                    if still && let Some(s) = state_at(map, camera, rect, at, ppp) {
                        st.events.push(ToolEvent::PickOwner(s));
                    }
                }
            }
        }
        ctx.request_repaint();
        true
    }
}
