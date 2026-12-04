//! Painting provinces on the map (Studio part 5, the Map tab's "States"
//! mode): a [`MapOverlay`] that turns the pointer into province gestures
//! and draws outlines, without knowing what the gestures mean.
//!
//! - Painting ([`ProvinceToolState::painting`]): a primary click or drag
//!   collects the land and lake provinces under the pointer (the map does
//!   not pan; drag with another button to pan) and reports them as one
//!   [`ProvinceEvent::Paint`] when the button is released. Sea provinces
//!   are skipped ([`ProvinceToolState::over_sea`] says the pointer is on
//!   one, for a tooltip). Esc during a stroke cancels it; Esc otherwise
//!   reports [`ProvinceEvent::Stop`].
//! - Alt+click reports [`ProvinceEvent::Pick`] (paint into this province's
//!   state).
//! - Shift+click reports [`ProvinceEvent::Toggle`] (the province in or out
//!   of a selection the host keeps and gives back in
//!   [`ProvinceToolState::selected`], drawn outlined).
//! - Without painting, a plain click is left to the map (it selects).

use crate::camera::MapCamera;
use crate::pick::pick_drawn;
use crate::view::MapOverlay;
use egui::{Color32, Key, Modifiers, Pos2, Rect, Stroke, pos2, vec2};
use march_map::{Map, ProvinceId, Segment};
use std::sync::{Arc, Mutex};

/// What the user did with the tool, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvinceEvent {
    /// A stroke: the provinces painted, in order, each once.
    Paint(Vec<ProvinceId>),
    /// Alt+click on a province: paint into its state.
    Pick(ProvinceId),
    /// Shift+click: the province in or out of the selection.
    Toggle(ProvinceId),
    /// Esc without a stroke: stop painting.
    Stop,
}

/// What the host and the overlay share.
#[derive(Debug, Clone, Default)]
pub struct ProvinceToolState {
    /// Clicks and drags paint.
    pub painting: bool,
    /// The colour of the state painted into (a ring at the pointer).
    pub color: Option<Color32>,
    /// The outline colour of the selection and the stroke.
    pub accent: Option<Color32>,
    /// Provinces drawn outlined (the Shift+click selection).
    pub selected: Vec<ProvinceId>,
    /// The stroke being painted (empty when none).
    pub stroke: Vec<ProvinceId>,
    /// The pointer is over a sea province while painting.
    pub over_sea: bool,
    /// Gestures since the host last took them.
    pub events: Vec<ProvinceEvent>,
    gesture: Option<Gesture>,
    last_pointer: Option<Pos2>,
    /// Outlines drawn, with the provinces they were made from.
    outlines: Vec<(Vec<ProvinceId>, Arc<Vec<Segment>>)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    Paint,
    Toggle { at: Pos2 },
    Pick { at: Pos2 },
}

impl ProvinceToolState {
    pub fn take_events(&mut self) -> Vec<ProvinceEvent> {
        std::mem::take(&mut self.events)
    }

    /// The outline of `provinces`, made once per set.
    fn outline(&mut self, map: &Map, provinces: &[ProvinceId]) -> Arc<Vec<Segment>> {
        if let Some((_, o)) = self.outlines.iter().find(|(p, _)| p == provinces) {
            return o.clone();
        }
        let o = Arc::new(map.provinces_outline(provinces));
        self.outlines.push((provinces.to_vec(), o.clone()));
        if self.outlines.len() > 4 {
            self.outlines.remove(0);
        }
        o
    }
}

pub type SharedProvinceTool = Arc<Mutex<ProvinceToolState>>;

/// The overlay; see the module docs.
pub struct ProvinceTool {
    pub shared: SharedProvinceTool,
}

impl ProvinceTool {
    pub fn new(shared: SharedProvinceTool) -> Self {
        ProvinceTool { shared }
    }
}

/// The province under a screen point, and whether it is sea.
fn province_at(
    map: &Map,
    camera: &MapCamera,
    rect: Rect,
    at: Pos2,
    ppp: f32,
) -> Option<(ProvinceId, bool)> {
    let w = camera.to_map(rect, at)?;
    let p = pick_drawn(map, [w.x, w.y], camera.zoom, ppp)?;
    let sea = map.province(p)?.kind() == march_map::ProvinceKind::Sea;
    Some((p, sea))
}

/// Draws segments (map pixels) on every copy of the map in view.
fn draw_segments(
    painter: &egui::Painter,
    rect: Rect,
    camera: &MapCamera,
    segments: &[Segment],
    stroke: Stroke,
) {
    let visible = rect.expand(4.0);
    for dx in camera.copies(rect) {
        for s in segments {
            let a = camera.to_screen(rect, pos2(s.x0 as f32 + dx, s.y0 as f32));
            let b = camera.to_screen(rect, pos2(s.x1 as f32 + dx, s.y1 as f32));
            if visible.contains(a) || visible.contains(b) {
                painter.line_segment([a, b], stroke);
            }
        }
    }
}

impl MapOverlay for ProvinceTool {
    fn paint(&mut self, painter: &egui::Painter, rect: Rect, camera: &MapCamera, map: &Map) {
        let mut st = self.shared.lock().expect("tool state");
        let accent = st.accent.unwrap_or(Color32::from_rgb(0xe0, 0xb0, 0x40));
        let selected = st.selected.clone();
        if !selected.is_empty() {
            let o = st.outline(map, &selected);
            draw_segments(
                painter,
                rect,
                camera,
                &o,
                Stroke::new(3.2, Color32::from_black_alpha(150)),
            );
            draw_segments(painter, rect, camera, &o, Stroke::new(1.8, accent));
        }
        let stroke = st.stroke.clone();
        if !stroke.is_empty() {
            let o = st.outline(map, &stroke);
            let c = st.color.unwrap_or(accent);
            draw_segments(painter, rect, camera, &o, Stroke::new(2.4, c));
        }
        if st.painting
            && let Some(p) = painter
                .ctx()
                .pointer_hover_pos()
                .filter(|p| rect.contains(*p))
        {
            let c = st.color.unwrap_or(accent);
            if st.over_sea {
                // Not paintable: a crossed ring.
                let s = Stroke::new(1.6, Color32::from_rgb(230, 90, 80));
                painter.circle_stroke(p, 7.5, s);
                painter.line_segment([p + vec2(-5.0, -5.0), p + vec2(5.0, 5.0)], s);
            } else {
                painter.circle(
                    p,
                    7.0,
                    c.gamma_multiply(0.85),
                    Stroke::new(1.5, Color32::WHITE),
                );
                painter.circle_stroke(p, 8.5, Stroke::new(1.0, Color32::from_black_alpha(160)));
            }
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
        let (pressed, down, released, pos, hover, mods) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.pointer.hover_pos(),
                i.modifiers,
            )
        });
        let ppp = ctx.pixels_per_point();
        st.over_sea = st.painting
            && hover
                .filter(|p| rect.contains(*p))
                .and_then(|p| province_at(map, camera, rect, p, ppp))
                .is_some_and(|(_, sea)| sea);
        if (st.painting || st.gesture.is_some())
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            if st.gesture.is_some() {
                st.gesture = None;
                st.stroke.clear();
            } else {
                st.events.push(ProvinceEvent::Stop);
            }
            return true;
        }
        if pressed
            && resp.contains_pointer()
            && let Some(p) = pos
        {
            st.gesture = Some(if mods.alt {
                Gesture::Pick { at: p }
            } else if mods.shift {
                Gesture::Toggle { at: p }
            } else if st.painting {
                Gesture::Paint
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
        let still = |at: Pos2| pos.is_none_or(|p| p.distance(at) < 6.0);
        match gesture {
            Gesture::Paint => {
                if down && let Some(p) = pos {
                    // Sample the way from the last position, so a fast
                    // drag does not skip a province.
                    let from = st.last_pointer.unwrap_or(p);
                    let steps = (from.distance(p) / 3.0).ceil().max(1.0) as usize;
                    for k in 0..=steps {
                        let q = from + (p - from) * (k as f32 / steps as f32);
                        if let Some((id, false)) = province_at(map, camera, rect, q, ppp)
                            && id != 0
                            && !st.stroke.contains(&id)
                        {
                            st.stroke.push(id);
                        }
                    }
                    st.last_pointer = Some(p);
                }
                if released || !down {
                    let stroke = std::mem::take(&mut st.stroke);
                    if !stroke.is_empty() {
                        st.events.push(ProvinceEvent::Paint(stroke));
                    }
                    st.gesture = None;
                    st.last_pointer = None;
                }
            }
            Gesture::Toggle { at } => {
                if released || !down {
                    st.gesture = None;
                    if still(at)
                        && let Some((id, false)) = province_at(map, camera, rect, at, ppp)
                    {
                        st.events.push(ProvinceEvent::Toggle(id));
                    }
                }
            }
            Gesture::Pick { at } => {
                if released || !down {
                    st.gesture = None;
                    if still(at)
                        && let Some((id, _)) = province_at(map, camera, rect, at, ppp)
                    {
                        st.events.push(ProvinceEvent::Pick(id));
                    }
                }
            }
        }
        ctx.request_repaint();
        true
    }
}
