//! The Map tab's Army layer (`march_studio_map::MapOverlay`): a counter per
//! province with divisions (`⚔ 3`), which the user drags to another
//! province to move those divisions, clicks to select them, and "+ Place
//! division" then a click on a province.
//!
//! The overlay only draws and reports: the Map tab owns a clone
//! ([`ArmyOverlay`] is a shared handle), feeds it the counters of the army
//! it shows each frame ([`ArmyOverlay::set_counters`]) and turns its
//! [`OverlayEvent`]s into edits ([`crate::ops`]).

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use march_map::{Map, ProvinceId};
use march_studio_map::{MapCamera, MapOverlay};
use march_studio_ui::{Theme, icons};
use std::cell::RefCell;
use std::rc::Rc;

/// The divisions in one province.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counter {
    pub province: ProvinceId,
    /// Indices into the army's divisions.
    pub divisions: Vec<usize>,
}

/// What the user did on the layer this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayEvent {
    /// A counter was dropped on another land province.
    Move {
        divisions: Vec<usize>,
        to: ProvinceId,
    },
    /// A counter was clicked.
    Select {
        province: ProvinceId,
        divisions: Vec<usize>,
    },
    /// "+ Place division": a land province was clicked.
    Place { province: ProvinceId },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    from: ProvinceId,
    pos: Pos2,
}

#[derive(Default)]
struct State {
    counters: Vec<Counter>,
    selected: Option<ProvinceId>,
    placing: bool,
    drag: Option<Drag>,
    events: Vec<OverlayEvent>,
}

/// A shared handle to the Army layer (clone it: one for the map view, one
/// for the Map tab).
#[derive(Clone, Default)]
pub struct ArmyOverlay(Rc<RefCell<State>>);

const H: f32 = 20.0;

/// Size of the counter of `n` divisions.
fn counter_size(n: usize) -> egui::Vec2 {
    let digits = n.to_string().len() as f32;
    vec2(30.0 + 7.5 * digits, H)
}

/// A province's anchor (its label point), on the copy of the map nearest
/// the view's centre.
fn anchor(map: &Map, camera: &MapCamera, rect: Rect, p: ProvinceId) -> Option<Pos2> {
    let pr = map.province(p)?;
    let w = camera.nearest_copy(pos2(pr.label[0] as f32 + 0.5, pr.label[1] as f32 + 0.5));
    Some(camera.to_screen(rect, w))
}

/// The land province under a screen point.
fn land_at(map: &Map, camera: &MapCamera, rect: Rect, at: Pos2) -> Option<ProvinceId> {
    let w = camera.to_map(rect, at)?;
    let p = map.province_at(w.x as u32, w.y as u32)?;
    map.province(p)
        .filter(|pr| !pr.kind().is_water())
        .map(|_| p)
}

impl ArmyOverlay {
    pub fn new() -> ArmyOverlay {
        ArmyOverlay::default()
    }

    /// The counters to show (replaces the previous ones; a selection or a
    /// drag of a province that no longer has divisions ends).
    pub fn set_counters(&self, counters: Vec<Counter>) {
        let mut s = self.0.borrow_mut();
        if s.selected
            .is_some_and(|p| !counters.iter().any(|c| c.province == p))
        {
            s.selected = None;
        }
        if s.drag
            .is_some_and(|d| !counters.iter().any(|c| c.province == d.from))
        {
            s.drag = None;
        }
        s.counters = counters;
    }

    pub fn counters(&self) -> Vec<Counter> {
        self.0.borrow().counters.clone()
    }

    /// "+ Place division": the next click on a land province places one.
    pub fn set_placing(&self, on: bool) {
        self.0.borrow_mut().placing = on;
    }

    pub fn placing(&self) -> bool {
        self.0.borrow().placing
    }

    pub fn selected(&self) -> Option<ProvinceId> {
        self.0.borrow().selected
    }

    pub fn set_selected(&self, province: Option<ProvinceId>) {
        self.0.borrow_mut().selected = province;
    }

    /// Whether a counter is being dragged.
    pub fn dragging(&self) -> bool {
        self.0.borrow().drag.is_some()
    }

    /// What happened since the last call.
    pub fn take_events(&self) -> Vec<OverlayEvent> {
        std::mem::take(&mut self.0.borrow_mut().events)
    }

    /// Where province `p`'s counter is on screen (tests, tools).
    pub fn counter_rect(
        &self,
        map: &Map,
        camera: &MapCamera,
        rect: Rect,
        p: ProvinceId,
    ) -> Option<Rect> {
        let s = self.0.borrow();
        let c = s.counters.iter().find(|c| c.province == p)?;
        let at = anchor(map, camera, rect, p)?;
        Some(Rect::from_center_size(at, counter_size(c.divisions.len())))
    }

    fn hit(&self, map: &Map, camera: &MapCamera, rect: Rect, at: Pos2) -> Option<Counter> {
        let s = self.0.borrow();
        // Last drawn is on top.
        s.counters
            .iter()
            .rev()
            .find(|c| {
                anchor(map, camera, rect, c.province).is_some_and(|a| {
                    Rect::from_center_size(a, counter_size(c.divisions.len()))
                        .expand(2.0)
                        .contains(at)
                })
            })
            .cloned()
    }
}

/// Counter colours of the theme: an olive chip in Wartime, the theme's
/// success tint in any other.
fn colours(theme: &Theme) -> (Color32, Color32, Color32) {
    let p = &theme.palette;
    let mix = |a: Color32, b: Color32, t: f32| {
        let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
    };
    let fill = mix(p.bg_panel, p.success, 0.28);
    let border = mix(p.success, p.text, 0.3);
    (fill, border, p.text)
}

fn paint_counter(
    painter: &egui::Painter,
    theme: &Theme,
    r: Rect,
    n: usize,
    selected: bool,
    faded: bool,
) {
    let (fill, border, text) = colours(theme);
    let a = if faded { 0.45 } else { 1.0 };
    let shadow = r.translate(vec2(1.0, 2.0));
    painter.rect_filled(
        shadow,
        CornerRadius::same(3),
        Color32::from_black_alpha((90.0 * a) as u8),
    );
    painter.rect(
        r,
        CornerRadius::same(3),
        fill.gamma_multiply(a),
        Stroke::new(
            if selected { 2.0 } else { 1.0 },
            if selected {
                theme.palette.accent
            } else {
                border.gamma_multiply(a)
            },
        ),
        StrokeKind::Inside,
    );
    painter.text(
        pos2(r.left() + 6.0, r.center().y),
        Align2::LEFT_CENTER,
        icons::SWORD,
        FontId::proportional(12.0),
        text.gamma_multiply(a),
    );
    painter.text(
        pos2(r.right() - 7.0, r.center().y + 0.5),
        Align2::RIGHT_CENTER,
        n.to_string(),
        FontId::proportional(12.0),
        text.gamma_multiply(a),
    );
}

impl MapOverlay for ArmyOverlay {
    fn paint(&mut self, painter: &egui::Painter, rect: Rect, camera: &MapCamera, map: &Map) {
        let theme = Theme::current(painter.ctx());
        let s = self.0.borrow();
        for c in &s.counters {
            let Some(at) = anchor(map, camera, rect, c.province) else {
                continue;
            };
            let r = Rect::from_center_size(at, counter_size(c.divisions.len()));
            if !rect.intersects(r) {
                continue;
            }
            let dragged = s.drag.is_some_and(|d| d.from == c.province);
            paint_counter(
                painter,
                &theme,
                r,
                c.divisions.len(),
                s.selected == Some(c.province),
                dragged,
            );
        }
        if let Some(d) = s.drag
            && let Some(c) = s.counters.iter().find(|c| c.province == d.from)
        {
            let target = land_at(map, camera, rect, d.pos);
            if let Some(t) = target.filter(|t| *t != d.from)
                && let Some(at) = anchor(map, camera, rect, t)
            {
                painter.circle_stroke(at, 9.0, Stroke::new(2.0, theme.palette.accent));
                painter.circle_filled(at, 3.0, theme.palette.accent);
            }
            if let Some(from) = anchor(map, camera, rect, d.from) {
                painter.line_segment(
                    [from, d.pos],
                    Stroke::new(1.5, theme.palette.accent.gamma_multiply(0.7)),
                );
            }
            let r = Rect::from_center_size(d.pos, counter_size(c.divisions.len()));
            paint_counter(painter, &theme, r, c.divisions.len(), true, false);
        }
        if s.placing
            && let Some(at) = painter.ctx().input(|i| i.pointer.hover_pos())
            && rect.contains(at)
        {
            let ok = land_at(map, camera, rect, at).is_some();
            let colour = if ok {
                theme.palette.accent
            } else {
                theme.palette.text_faint
            };
            painter.circle_stroke(at, 8.0, Stroke::new(1.5, colour));
            painter.line_segment(
                [at - vec2(12.0, 0.0), at + vec2(12.0, 0.0)],
                Stroke::new(1.0, colour),
            );
            painter.line_segment(
                [at - vec2(0.0, 12.0), at + vec2(0.0, 12.0)],
                Stroke::new(1.0, colour),
            );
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
        let (pointer, origin, escape) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if escape {
            let mut s = self.0.borrow_mut();
            s.placing = false;
            s.drag = None;
        }
        // A drag that started on a counter moves it.
        if resp.drag_started()
            && let Some(o) = origin
            && let Some(c) = self.hit(map, camera, rect, o)
        {
            self.0.borrow_mut().drag = Some(Drag {
                from: c.province,
                pos: pointer.unwrap_or(o),
            });
            return true;
        }
        let drag = self.0.borrow().drag;
        if let Some(d) = drag {
            let pos = pointer.unwrap_or(d.pos);
            if resp.drag_stopped() || !resp.dragged() {
                let mut s = self.0.borrow_mut();
                s.drag = None;
                let divisions = s
                    .counters
                    .iter()
                    .find(|c| c.province == d.from)
                    .map(|c| c.divisions.clone())
                    .unwrap_or_default();
                if let Some(to) = land_at(map, camera, rect, pos).filter(|t| *t != d.from)
                    && !divisions.is_empty()
                {
                    s.events.push(OverlayEvent::Move { divisions, to });
                    s.selected = Some(to);
                }
            } else {
                self.0.borrow_mut().drag = Some(Drag { pos, ..d });
                ctx.request_repaint();
            }
            return true;
        }
        if resp.clicked()
            && let Some(at) = pointer
        {
            if let Some(c) = self.hit(map, camera, rect, at) {
                let mut s = self.0.borrow_mut();
                s.selected = Some(c.province);
                s.events.push(OverlayEvent::Select {
                    province: c.province,
                    divisions: c.divisions,
                });
                return true;
            }
            if self.placing() {
                if let Some(p) = land_at(map, camera, rect, at) {
                    let mut s = self.0.borrow_mut();
                    s.placing = false;
                    s.selected = Some(p);
                    s.events.push(OverlayEvent::Place { province: p });
                }
                return true;
            }
        }
        if self.placing() {
            ctx.request_repaint();
        }
        false
    }
}
