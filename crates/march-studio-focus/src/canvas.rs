//! The focus tree canvas: custom-drawn boxes and lines on a game-unit
//! grid, pan/zoom, selection and the editing gestures. It never edits
//! anything itself: gestures come out as [`Action`]s for the view to turn
//! into `EditOp`s.

use crate::camera::Camera;
use crate::edits::{self, Anchor};
use crate::model::{Edge, FocusBox, TreeModel};
use crate::style::CanvasStyle;
use egui::epaint::{CornerRadius, PathShape, PathStroke};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Color32, Context, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, TextFormat, TextureHandle, Ui, Vec2, pos2, vec2,
};
use march_ir::ir::LayoutHint;
use march_preview::EdgeKind;

/// Game unit sizes in canvas pixels (as `march preview` draws them).
pub const UNIT_X: f32 = march_preview::UNIT_X as f32;
pub const UNIT_Y: f32 = march_preview::UNIT_Y as f32;
pub const BOX_W: f32 = march_preview::BOX_W as f32;
pub const BOX_H: f32 = 88.0;

/// Where focus icons come from (the Studio's sprite cache).
pub trait IconSource {
    /// `None`: draw no icon.
    fn icon(&mut self, ctx: &Context, sprite: &str) -> Option<TextureHandle>;
}

/// No icons (tests, or before sprites are available).
pub struct NoIcons;

impl IconSource for NoIcons {
    fn icon(&mut self, _ctx: &Context, _sprite: &str) -> Option<TextureHandle> {
        None
    }
}

/// The box of a focus at grid cell `(x, y)`, in world coordinates.
pub fn cell_rect(x: i32, y: i32) -> Rect {
    Rect::from_min_size(
        pos2(x as f32 * UNIT_X, y as f32 * UNIT_Y),
        vec2(BOX_W, BOX_H),
    )
}

/// The grid cell whose box would start nearest to a world point given as a
/// box's top-left.
fn snap(world_min: Pos2) -> (i32, i32) {
    (
        (world_min.x / UNIT_X).round() as i32,
        (world_min.y / UNIT_Y).round() as i32,
    )
}

/// What the user asked for; focuses are named by generated ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The selection changed (first = primary).
    Select(Vec<String>),
    Move(Vec<(String, (i32, i32))>),
    Anchor {
        id: String,
        anchor: Anchor,
        target: String,
    },
    Pin(String),
    ClearLayout(String),
    AddPrerequisite {
        child: String,
        parent: String,
        or: bool,
    },
    RemovePrerequisite {
        child: String,
        parent: String,
    },
    SetExclusive(String, String),
    RemoveExclusive(String, String),
    NewFocus {
        name: String,
        cell: (i32, i32),
    },
    Delete(Vec<String>),
    GoToSource(String),
    /// Pick the tree's country on the map (the "for BEL" chip).
    PickTarget,
}

#[derive(Debug, Clone, Default, PartialEq)]
enum Drag {
    #[default]
    None,
    Pan,
    /// Moving the selection; world points of the grab and the pointer.
    Move {
        ids: Vec<String>,
        grab: Pos2,
        cur: Pos2,
    },
    /// Drawing a prerequisite from `from`'s bottom handle.
    Link {
        from: String,
        cur: Pos2,
    },
    Rubber {
        start: Pos2,
        cur: Pos2,
        additive: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Handle(usize),
    Focus(usize),
    Edge(usize),
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
enum ContextTarget {
    Focus(String),
    Edge(Edge, String, String),
    Empty((i32, i32)),
}

/// "Anchor instead?" offered after dropping a focus next to another one.
#[derive(Debug, Clone, PartialEq)]
struct Offer {
    id: String,
    anchor: Anchor,
    target: String,
    until: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct Prompt {
    cell: (i32, i32),
    name: String,
    error: Option<String>,
    opened: bool,
}

/// Canvas state that survives frames (and model rebuilds: everything is
/// keyed by generated ID).
#[derive(Debug)]
pub struct Canvas {
    pub camera: Camera,
    /// Selected focuses, primary first.
    pub selected: Vec<String>,
    drag: Drag,
    offer: Option<Offer>,
    prompt: Option<Prompt>,
    confirm_delete: Option<Vec<String>>,
    context: Option<ContextTarget>,
    framed: bool,
    last_time: Option<f64>,
    /// Where the canvas was drawn last frame (screen space).
    pub view: Rect,
    /// The automatic position of the focus being dragged (its
    /// `@layout(dx:, dy:)` base), filled in by the view, which has the pack.
    pub move_base: Option<(String, (i32, i32))>,
    /// The tree's country as shown under the title (`BEL · Belgium`),
    /// filled in by the view; `None`: no chip.
    pub target: Option<String>,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas {
            camera: Camera::default(),
            selected: Vec::new(),
            drag: Drag::None,
            offer: None,
            prompt: None,
            confirm_delete: None,
            context: None,
            framed: false,
            last_time: None,
            view: Rect::NOTHING,
            move_base: None,
            target: None,
        }
    }
}

/// Per-frame geometry.
struct Frame<'a> {
    view: Rect,
    cam: &'a Camera,
}

impl Frame<'_> {
    fn rect(&self, n: &FocusBox) -> Rect {
        self.cam.rect_to_screen(self.view, cell_rect(n.x, n.y))
    }
    fn handle(&self, n: &FocusBox) -> Pos2 {
        let r = self.rect(n);
        pos2(r.center().x, r.bottom())
    }
}

/// The polyline of a prerequisite edge (screen space): down from the
/// parent, across just above the child's row, down into the child.
fn edge_path(f: &Frame, from: &FocusBox, to: &FocusBox) -> Vec<Pos2> {
    edge_route(f, f.rect(from), f.rect(to))
}

fn edge_route(f: &Frame, a: Rect, b: Rect) -> Vec<Pos2> {
    let start = pos2(a.center().x, a.bottom());
    let end = pos2(b.center().x, b.top());
    if (start.x - end.x).abs() < 0.5 || end.y <= start.y {
        return vec![start, end];
    }
    let mid = end.y - (UNIT_Y - BOX_H) * 0.5 * f.cam.zoom;
    vec![start, pos2(start.x, mid), pos2(end.x, mid), end]
}

/// The two ends of an exclusive line and its marker position.
fn exclusive_line(f: &Frame, a: &FocusBox, b: &FocusBox) -> (Pos2, Pos2, Pos2) {
    let (ra, rb) = (f.rect(a), f.rect(b));
    if a.y == b.y {
        let (l, r) = if ra.center().x <= rb.center().x {
            (ra, rb)
        } else {
            (rb, ra)
        };
        let p = pos2(l.right(), l.center().y);
        let q = pos2(r.left(), r.center().y);
        (p, q, p + (q - p) * 0.5)
    } else {
        let (p, q) = (ra.center(), rb.center());
        (p, q, p + (q - p) * 0.5)
    }
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

fn editable(n: &FocusBox) -> bool {
    !n.read_only && n.decl.is_some()
}

/// Whole grid cells of a drag by `d` world units.
fn cells(d: Vec2) -> (i32, i32) {
    ((d.x / UNIT_X).round() as i32, (d.y / UNIT_Y).round() as i32)
}

impl Canvas {
    /// The first focus of a move being dragged.
    pub fn dragged_focus(&self) -> Option<&str> {
        match &self.drag {
            Drag::Move { ids, .. } => ids.first().map(String::as_str),
            _ => None,
        }
    }

    /// The hint line while moving: the `@layout` the drop writes.
    pub fn move_hint(&self, model: &TreeModel) -> String {
        let Drag::Move { ids, grab, cur } = &self.drag else {
            return String::new();
        };
        let (ddx, ddy) = cells(*cur - *grab);
        let Some(n) = ids
            .first()
            .and_then(|id| model.find(id))
            .map(|i| &model.nodes[i])
        else {
            return String::new();
        };
        // The base is the automatic position: known from the view, or the
        // current one when the focus has no hint yet.
        let base = match (&self.move_base, &model.ir.children[n.child].layout) {
            (Some((id, b)), _) if *id == n.id => Some(*b),
            (_, None) => Some((n.x, n.y)),
            (_, Some(LayoutHint::Offset { dx, dy })) => Some((n.x - dx, n.y - dy)),
            _ => None,
        };
        let more = if ids.len() > 1 {
            format!(" (and {} more)", ids.len() - 1)
        } else {
            String::new()
        };
        let at = (n.x + ddx, n.y + ddy);
        match base {
            Some(b) if at == b => {
                format!(
                    "Release to put {}{more} back at its automatic place (removes @layout) · Esc cancels",
                    n.name
                )
            }
            Some(b) => {
                let hint = LayoutHint::Offset {
                    dx: at.0 - b.0,
                    dy: at.1 - b.1,
                };
                let args = edits::layout_args(&hint, &|s| s.to_owned());
                format!(
                    "Release to move {}{more}: @layout({args}) · Esc cancels",
                    n.name
                )
            }
            None => format!("Release to move {}{more} · Esc cancels", n.name),
        }
    }

    pub fn new() -> Canvas {
        Canvas::default()
    }

    /// The selection changed from outside (e.g. the Hierarchy).
    pub fn select_from_outside(&mut self, id: Option<&str>) {
        match id {
            Some(id) if self.selected.first().map(String::as_str) != Some(id) => {
                self.selected = vec![id.to_owned()];
            }
            None if !self.selected.is_empty() => self.selected.clear(),
            _ => {}
        }
    }

    fn hit(&self, f: &Frame, model: &TreeModel, p: Pos2, hovered: Option<usize>) -> Hit {
        let handle_r = (7.0 * f.cam.zoom).max(6.0) + 3.0;
        for i in hovered.into_iter().chain(self.selected_indices(model)) {
            let n = &model.nodes[i];
            if editable(n) && (f.handle(n) - p).length() <= handle_r {
                return Hit::Handle(i);
            }
        }
        if let Some(i) = model.nodes.iter().rposition(|n| f.rect(n).contains(p)) {
            return Hit::Focus(i);
        }
        let tol = 6.0;
        for (k, e) in model.edges.iter().enumerate() {
            let (a, b) = (&model.nodes[e.from], &model.nodes[e.to]);
            let near = match e.kind {
                EdgeKind::Prerequisite { .. } => {
                    let path = edge_path(f, a, b);
                    path.windows(2)
                        .any(|w| dist_to_segment(p, w[0], w[1]) <= tol)
                }
                EdgeKind::Exclusive => {
                    let (s, t, m) = exclusive_line(f, a, b);
                    (m - p).length() <= 10.0 || dist_to_segment(p, s, t) <= tol
                }
            };
            if near {
                return Hit::Edge(k);
            }
        }
        Hit::Empty
    }

    fn selected_indices<'a>(&'a self, model: &'a TreeModel) -> impl Iterator<Item = usize> + 'a {
        self.selected.iter().filter_map(|id| model.find(id))
    }

    fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|s| s == id)
    }

    /// Frames the whole tree (eased unless `instant`).
    pub fn frame_all(&mut self, view: Rect, model: &TreeModel, instant: bool) {
        let mut world: Option<Rect> = None;
        for n in &model.nodes {
            let r = cell_rect(n.x, n.y);
            world = Some(world.map_or(r, |w| w.union(r)));
        }
        let world = world.unwrap_or_else(|| cell_rect(0, 0));
        self.camera.frame(view, world, instant);
    }

    /// Draws the canvas and handles input. Returns what the user asked for.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        model: &TreeModel,
        icons: &mut dyn IconSource,
        style: &CanvasStyle,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let (view, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.view = view;
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        let dt = self.last_time.map_or(0.0, |t| (now - t) as f32);
        self.last_time = Some(now);
        if !self.framed && !model.nodes.is_empty() {
            self.frame_all(view, model, true);
            self.framed = true;
        }
        // Drop selections of focuses that are gone.
        let before = self.selected.len();
        self.selected.retain(|id| model.find(id).is_some());
        if self.selected.len() != before {
            actions.push(Action::Select(self.selected.clone()));
        }

        // ---- input -------------------------------------------------------
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| view.contains(*p));
        let (modifiers, space) = ui.input(|i| (i.modifiers, i.key_down(Key::Space)));
        if let Some(p) = pointer {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let mut factor = zoom;
            if scroll.y != 0.0 && !modifiers.shift {
                factor *= (scroll.y * 0.0025).exp();
            }
            if (factor - 1.0).abs() > 1e-4 {
                self.camera.zoom_at(view, p, factor);
            }
            if modifiers.shift && scroll.y != 0.0 {
                self.camera.pan_by(vec2(scroll.y, 0.0));
            }
        }
        if self.camera.animate(dt) {
            ctx.request_repaint();
        }
        let f = Frame {
            view,
            cam: &self.camera.clone(),
        };

        let hovered_focus = pointer.and_then(|p| match self.hit(&f, model, p, None) {
            Hit::Focus(i) | Hit::Handle(i) => Some(i),
            _ => None,
        });
        let hover_hit = pointer.map(|p| self.hit(&f, model, p, hovered_focus));

        // Drag start.
        if resp.drag_started() {
            let origin = ui
                .input(|i| i.pointer.press_origin())
                .unwrap_or(view.center());
            let world = self.camera.to_world(view, origin);
            let pressed_middle_or_right = ui.input(|i| {
                i.pointer.button_down(PointerButton::Middle)
                    || i.pointer.button_down(PointerButton::Secondary)
            });
            self.offer = None;
            self.drag = if pressed_middle_or_right || space {
                Drag::Pan
            } else {
                match self.hit(&f, model, origin, hovered_focus) {
                    Hit::Handle(i) => Drag::Link {
                        from: model.nodes[i].id.clone(),
                        cur: world,
                    },
                    Hit::Focus(i) => {
                        let id = model.nodes[i].id.clone();
                        if !self.is_selected(&id) {
                            if modifiers.command || modifiers.shift {
                                self.selected.push(id.clone());
                            } else {
                                self.selected = vec![id.clone()];
                            }
                            actions.push(Action::Select(self.selected.clone()));
                        }
                        let ids: Vec<String> = self
                            .selected
                            .iter()
                            .filter(|s| model.find(s).is_some_and(|k| editable(&model.nodes[k])))
                            .cloned()
                            .collect();
                        if ids.is_empty() {
                            Drag::None
                        } else {
                            Drag::Move {
                                ids,
                                grab: world,
                                cur: world,
                            }
                        }
                    }
                    _ => Drag::Rubber {
                        start: world,
                        cur: world,
                        additive: modifiers.command || modifiers.shift,
                    },
                }
            };
        }
        // Dragging.
        if resp.dragged() {
            let cur = resp
                .interact_pointer_pos()
                .map(|p| self.camera.to_world(view, p));
            match (&mut self.drag, cur) {
                (Drag::Pan, _) => self.camera.pan_by(resp.drag_delta()),
                (Drag::Move { cur: c, .. }, Some(w))
                | (Drag::Link { cur: c, .. }, Some(w))
                | (Drag::Rubber { cur: c, .. }, Some(w)) => *c = w,
                _ => {}
            }
        }
        // Drop.
        if resp.drag_stopped() {
            match std::mem::take(&mut self.drag) {
                Drag::Move { ids, grab, cur } => {
                    self.move_base = None;
                    let delta = cells(cur - grab);
                    if delta != (0, 0) {
                        let moves: Vec<(String, (i32, i32))> = ids
                            .iter()
                            .filter_map(|id| model.find(id))
                            .map(|i| {
                                let n = &model.nodes[i];
                                (n.id.clone(), (n.x + delta.0, n.y + delta.1))
                            })
                            .collect();
                        if let [(id, cell)] = moves.as_slice()
                            && let Some((anchor, target)) = neighbour_slot(model, id, *cell)
                        {
                            self.offer = Some(Offer {
                                id: id.clone(),
                                anchor,
                                target,
                                until: now + 8.0,
                            });
                        }
                        actions.push(Action::Move(moves));
                    }
                }
                Drag::Link { from, cur } => {
                    let screen = self.camera.to_screen(view, cur);
                    if let Some(i) = model.nodes.iter().rposition(|n| f.rect(n).contains(screen))
                        && model.nodes[i].id != from
                    {
                        actions.push(Action::AddPrerequisite {
                            child: model.nodes[i].id.clone(),
                            parent: from,
                            or: modifiers.command,
                        });
                    }
                }
                Drag::Rubber {
                    start,
                    cur,
                    additive,
                } => {
                    let area = Rect::from_two_pos(start, cur);
                    if !additive {
                        self.selected.clear();
                    }
                    for n in &model.nodes {
                        if area.intersects(cell_rect(n.x, n.y)) && !self.is_selected(&n.id) {
                            self.selected.push(n.id.clone());
                        }
                    }
                    actions.push(Action::Select(self.selected.clone()));
                }
                Drag::Pan | Drag::None => {}
            }
        }
        // Clicks.
        if resp.clicked() {
            resp.request_focus();
            self.offer = None;
            let hit = pointer.map_or(Hit::Empty, |p| self.hit(&f, model, p, hovered_focus));
            match hit {
                Hit::Focus(i) | Hit::Handle(i) => {
                    let id = model.nodes[i].id.clone();
                    if modifiers.command || modifiers.shift {
                        if let Some(k) = self.selected.iter().position(|s| *s == id) {
                            self.selected.remove(k);
                        } else {
                            self.selected.insert(0, id);
                        }
                    } else {
                        self.selected = vec![id];
                    }
                }
                _ => self.selected.clear(),
            }
            actions.push(Action::Select(self.selected.clone()));
        }
        if resp.double_clicked()
            && let Some(p) = pointer
            && matches!(self.hit(&f, model, p, None), Hit::Empty)
        {
            let w = self.camera.to_world(view, p) - vec2(BOX_W / 2.0, BOX_H / 2.0);
            self.prompt = Some(Prompt {
                cell: snap(w),
                name: String::new(),
                error: None,
                opened: false,
            });
        }
        if resp.secondary_clicked()
            && let Some(p) = pointer
        {
            self.context = Some(match self.hit(&f, model, p, hovered_focus) {
                Hit::Focus(i) | Hit::Handle(i) => {
                    let id = model.nodes[i].id.clone();
                    if !self.is_selected(&id) {
                        self.selected = vec![id.clone()];
                        actions.push(Action::Select(self.selected.clone()));
                    }
                    ContextTarget::Focus(id)
                }
                Hit::Edge(k) => {
                    let e = model.edges[k];
                    ContextTarget::Edge(
                        e,
                        model.nodes[e.from].id.clone(),
                        model.nodes[e.to].id.clone(),
                    )
                }
                Hit::Empty => {
                    let w = self.camera.to_world(view, p) - vec2(BOX_W / 2.0, BOX_H / 2.0);
                    ContextTarget::Empty(snap(w))
                }
            });
        }
        // Keys (canvas focused or hovered, no text field active).
        let keys_for_us = (resp.has_focus() || resp.hovered()) && !ctx.egui_wants_keyboard_input()
            || resp.has_focus();
        if keys_for_us && self.prompt.is_none() && self.confirm_delete.is_none() {
            self.keys(ui, view, model, &mut actions);
        }

        // ---- paint -------------------------------------------------------
        let painter = ui.painter_at(view);
        painter.rect_filled(view, 0.0, style.background);
        self.paint_grid(&painter, view, style);
        let moving: Option<(Vec<String>, Vec2)> = match &self.drag {
            Drag::Move { ids, grab, cur } => Some((ids.clone(), (*cur - *grab) * self.camera.zoom)),
            _ => None,
        };
        let shift = |id: &str| -> Vec2 {
            match &moving {
                Some((ids, d)) if ids.iter().any(|s| s == id) => *d,
                _ => Vec2::ZERO,
            }
        };
        let visible = view.expand(40.0);
        let highlight: Vec<usize> = self.selected_indices(model).chain(hovered_focus).collect();
        // Lines first (boxes cover their ends).
        let mut exclusives = Vec::new();
        for (k, e) in model.edges.iter().enumerate() {
            let (a, b) = (&model.nodes[e.from], &model.nodes[e.to]);
            let lit = highlight.contains(&e.from)
                || highlight.contains(&e.to)
                || matches!(hover_hit, Some(Hit::Edge(h)) if h == k);
            match e.kind {
                EdgeKind::Prerequisite { .. } => {
                    let path = edge_route(
                        &f,
                        f.rect(a).translate(shift(&a.id)),
                        f.rect(b).translate(shift(&b.id)),
                    );
                    let bb = Rect::from_points(&path);
                    if !bb.intersects(visible) {
                        continue;
                    }
                    let color = if lit {
                        style.line_highlight
                    } else {
                        style.line
                    };
                    let width = (if lit { 2.2 } else { 1.6 }) * self.camera.zoom.clamp(0.6, 1.4);
                    if e.alternative {
                        let dash = 7.0 * self.camera.zoom.max(0.5);
                        painter.extend(Shape::dashed_line(
                            &path,
                            Stroke::new(width, color),
                            dash,
                            dash * 0.7,
                        ));
                    } else {
                        painter.add(PathShape::line(path, PathStroke::new(width, color)));
                    }
                }
                EdgeKind::Exclusive => exclusives.push((k, lit)),
            }
        }
        for (k, lit) in &exclusives {
            let e = &model.edges[*k];
            let (a, b) = (&model.nodes[e.from], &model.nodes[e.to]);
            let (p, q, m) = exclusive_line(&f, a, b);
            if !Rect::from_two_pos(p, q).expand(12.0).intersects(visible) {
                continue;
            }
            let w = if *lit { 2.4 } else { 1.8 } * self.camera.zoom.clamp(0.6, 1.4);
            painter.line_segment([p, q], Stroke::new(w, style.exclusive));
            let r = 8.0 * self.camera.zoom.clamp(0.6, 1.3);
            painter.circle_filled(m, r, style.background);
            painter.circle_stroke(m, r, Stroke::new(w, style.exclusive));
            let d = vec2(r, -r) * 0.62;
            painter.line_segment([m - d, m + d], Stroke::new(w, style.exclusive));
        }
        // Boxes.
        let text_ok = self.camera.zoom * style.name_size >= 6.0;
        let link_target = match (&self.drag, pointer) {
            (Drag::Link { from, .. }, Some(p)) => model
                .nodes
                .iter()
                .rposition(|n| f.rect(n).contains(p) && n.id != *from),
            _ => None,
        };
        for (i, n) in model.nodes.iter().enumerate() {
            let d = shift(&n.id);
            let rect = f.rect(n);
            if d != Vec2::ZERO {
                // The slot it leaves.
                painter.rect_stroke(
                    rect,
                    style.corner_radius,
                    Stroke::new(1.0, style.box_border),
                    StrokeKind::Inside,
                );
                continue;
            }
            if !rect.intersects(visible) {
                continue;
            }
            let state = BoxState {
                selected: self.is_selected(&n.id),
                hovered: hovered_focus == Some(i) && matches!(self.drag, Drag::None),
                link_target: link_target == Some(i),
                ghost: false,
            };
            paint_box(
                &painter,
                &ctx,
                rect,
                n,
                style,
                state,
                self.camera.zoom,
                text_ok,
                icons,
            );
            if editable(n)
                && (state.hovered
                    || matches!(self.drag, Drag::Link { ref from, .. } if *from == n.id))
            {
                let h = f.handle(n);
                let r = (5.0 * self.camera.zoom).max(4.0);
                let over = matches!(hover_hit, Some(Hit::Handle(k)) if k == i);
                painter.circle_filled(h, r + if over { 2.0 } else { 0.0 }, style.accent);
                painter.circle_stroke(h, r + 2.5, Stroke::new(1.0, style.background));
            }
        }
        // Dragged boxes and their target slots on top.
        if let Some((ids, d)) = &moving {
            let cells = (
                (d.x / self.camera.zoom / UNIT_X).round() as i32,
                (d.y / self.camera.zoom / UNIT_Y).round() as i32,
            );
            for id in ids {
                let Some(i) = model.find(id) else { continue };
                let n = &model.nodes[i];
                let cell = (n.x + cells.0, n.y + cells.1);
                let slot = self.camera.rect_to_screen(view, cell_rect(cell.0, cell.1));
                let taken = model
                    .nodes
                    .iter()
                    .any(|o| !ids.contains(&o.id) && o.y == cell.1 && (o.x - cell.0).abs() < 2);
                let c = if taken { style.warning } else { style.accent };
                painter.rect_filled(slot, style.corner_radius, c.gamma_multiply(0.12));
                painter.extend(dashed_rect(slot, Stroke::new(1.5, c), 6.0));
                let rect = f.rect(n).translate(*d);
                let state = BoxState {
                    selected: true,
                    hovered: false,
                    link_target: false,
                    ghost: true,
                };
                paint_box(
                    &painter,
                    &ctx,
                    rect,
                    n,
                    style,
                    state,
                    self.camera.zoom,
                    text_ok,
                    icons,
                );
                if ids.len() == 1 {
                    let chip = if taken {
                        Some("occupied: it will slide aside".to_string())
                    } else {
                        neighbour_slot(model, id, cell).map(|(a, t)| {
                            let name = model
                                .find(&t)
                                .map_or(t.clone(), |k| model.nodes[k].name.clone());
                            format!("{} {name}", a.label())
                        })
                    };
                    let label = chip.unwrap_or_else(|| format!("x {} · y {}", cell.0, cell.1));
                    paint_chip(
                        &painter,
                        pos2(slot.center().x, slot.bottom() + 6.0),
                        &label,
                        style,
                        c,
                    );
                }
            }
        }
        // Link being drawn.
        if let (Drag::Link { cur, .. }, Some(i)) = (&self.drag, self.drag_link_from(model)) {
            let start = f.handle(&model.nodes[i]);
            let end = self.camera.to_screen(view, *cur);
            let or = modifiers.command;
            let c = style.accent;
            let pts = [
                start,
                pos2(start.x, (start.y + end.y) / 2.0),
                pos2(end.x, (start.y + end.y) / 2.0),
                end,
            ];
            if or {
                painter.extend(Shape::dashed_line(&pts, Stroke::new(2.0, c), 7.0, 5.0));
            } else {
                painter.add(PathShape::line(pts.to_vec(), PathStroke::new(2.0, c)));
            }
            painter.circle_filled(end, 4.0, c);
            let label = if or {
                "requires (OR group)"
            } else {
                "requires"
            };
            paint_chip(&painter, end + vec2(0.0, 12.0), label, style, c);
        }
        // Box select.
        if let Drag::Rubber { start, cur, .. } = &self.drag {
            let r = Rect::from_two_pos(
                self.camera.to_screen(view, *start),
                self.camera.to_screen(view, *cur),
            );
            painter.rect_filled(r, 2.0, style.box_select_fill);
            painter.rect_stroke(r, 2.0, Stroke::new(1.0, style.accent), StrokeKind::Inside);
        }
        // Overlays.
        self.paint_overlay(ui, &painter, view, model, style, &mut actions);
        if !matches!(self.drag, Drag::None) {
            ctx.request_repaint();
        }
        // Cursor.
        if resp.hovered() {
            let icon = match (&self.drag, hover_hit) {
                (Drag::Pan, _) => CursorIcon::Grabbing,
                (Drag::Move { .. }, _) => CursorIcon::Grabbing,
                (Drag::Link { .. }, _) => CursorIcon::Crosshair,
                (_, Some(Hit::Handle(_))) => CursorIcon::Crosshair,
                (_, Some(Hit::Focus(i))) if editable(&model.nodes[i]) => CursorIcon::Grab,
                (_, _) if space => CursorIcon::Grab,
                _ => CursorIcon::Default,
            };
            ctx.set_cursor_icon(icon);
        }

        // Tooltip for the hovered focus.
        let resp = match hovered_focus {
            Some(i) if matches!(self.drag, Drag::None) && self.context.is_none() => {
                let n = &model.nodes[i];
                resp.on_hover_ui_at_pointer(|ui| tooltip(ui, n, style))
            }
            _ => resp,
        };
        // Context menu.
        let mut menu_actions = Vec::new();
        let mut open_prompt = None;
        let mut confirm = None;
        let menu_open = resp
            .context_menu(|ui| {
                self.context_menu(ui, model, &mut menu_actions, &mut open_prompt, &mut confirm);
            })
            .is_some();
        if !menu_open && !resp.secondary_clicked() {
            self.context = None;
        }
        actions.extend(menu_actions);
        if let Some(cell) = open_prompt {
            self.prompt = Some(Prompt {
                cell,
                name: String::new(),
                error: None,
                opened: false,
            });
        }
        if let Some(ids) = confirm {
            self.confirm_delete = Some(ids);
        }
        self.prompt_ui(&ctx, model, &mut actions);
        self.confirm_ui(&ctx, model, style, &mut actions);
        actions
    }

    fn drag_link_from(&self, model: &TreeModel) -> Option<usize> {
        match &self.drag {
            Drag::Link { from, .. } => model.find(from),
            _ => None,
        }
    }

    fn keys(&mut self, ui: &Ui, view: Rect, model: &TreeModel, actions: &mut Vec<Action>) {
        let (del, esc, frame, all, arrows) = ui.input_mut(|i| {
            let arrows = [
                (Key::ArrowLeft, (-1, 0)),
                (Key::ArrowRight, (1, 0)),
                (Key::ArrowUp, (0, -1)),
                (Key::ArrowDown, (0, 1)),
            ]
            .into_iter()
            .find(|(k, _)| i.consume_key(Modifiers::NONE, *k))
            .map(|(_, d)| d);
            (
                i.consume_key(Modifiers::NONE, Key::Delete)
                    || i.consume_key(Modifiers::NONE, Key::Backspace),
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::F),
                i.consume_key(Modifiers::COMMAND, Key::A),
                arrows,
            )
        });
        if esc {
            if !matches!(self.drag, Drag::None) {
                self.drag = Drag::None;
            } else if !self.selected.is_empty() {
                self.selected.clear();
                actions.push(Action::Select(Vec::new()));
            }
            self.offer = None;
        }
        if frame {
            let sel: Vec<usize> = self.selected_indices(model).collect();
            if sel.is_empty() {
                self.frame_all(view, model, false);
            } else {
                let r = sel
                    .iter()
                    .map(|&i| cell_rect(model.nodes[i].x, model.nodes[i].y))
                    .reduce(|a, b| a.union(b))
                    .expect("not empty");
                self.camera.frame(view, r.expand(UNIT_X), false);
            }
        }
        if all {
            self.selected = model.nodes.iter().map(|n| n.id.clone()).collect();
            actions.push(Action::Select(self.selected.clone()));
        }
        if del {
            let ids: Vec<String> = self
                .selected_indices(model)
                .filter(|&i| editable(&model.nodes[i]))
                .map(|i| model.nodes[i].id.clone())
                .collect();
            if !ids.is_empty() {
                self.confirm_delete = Some(ids);
            }
        }
        if let Some((dx, dy)) = arrows {
            let moves: Vec<(String, (i32, i32))> = self
                .selected_indices(model)
                .filter(|&i| editable(&model.nodes[i]))
                .map(|i| {
                    let n = &model.nodes[i];
                    (n.id.clone(), (n.x + dx, n.y + dy))
                })
                .collect();
            if !moves.is_empty() {
                actions.push(Action::Move(moves));
            }
        }
    }

    fn paint_grid(&self, painter: &egui::Painter, view: Rect, style: &CanvasStyle) {
        let world = self.camera.visible(view);
        let z = self.camera.zoom;
        // Columns every game unit, rows every row; majors every 2 units.
        let x0 = (world.min.x / UNIT_X).floor() as i64;
        let x1 = (world.max.x / UNIT_X).ceil() as i64;
        let minor_ok = UNIT_X * z >= 14.0;
        for gx in x0..=x1 {
            let major = gx % 2 == 0;
            if !major && !minor_ok {
                continue;
            }
            let sx = self.camera.to_screen(view, pos2(gx as f32 * UNIT_X, 0.0)).x;
            let c = if major {
                style.grid_major
            } else {
                style.grid_minor
            };
            painter.line_segment(
                [pos2(sx, view.top()), pos2(sx, view.bottom())],
                Stroke::new(1.0, c),
            );
        }
        let y0 = (world.min.y / UNIT_Y).floor() as i64;
        let y1 = (world.max.y / UNIT_Y).ceil() as i64;
        for gy in y0..=y1 {
            let sy = self.camera.to_screen(view, pos2(0.0, gy as f32 * UNIT_Y)).y;
            painter.line_segment(
                [pos2(view.left(), sy), pos2(view.right(), sy)],
                Stroke::new(1.0, style.grid_major),
            );
        }
    }

    fn paint_overlay(
        &mut self,
        ui: &mut Ui,
        painter: &egui::Painter,
        view: Rect,
        model: &TreeModel,
        style: &CanvasStyle,
        actions: &mut Vec<Action>,
    ) {
        // Title and counts, top left.
        let title = model.tree.segments.last().map_or("", |s| s.1.as_str());
        let t = painter.text(
            view.min + vec2(16.0, 12.0),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(18.0),
            style.text,
        );
        let generated = model.nodes.iter().filter(|n| n.read_only).count();
        let mut counts = format!("{} focuses", model.nodes.len());
        if generated > 0 {
            counts.push_str(&format!(" · {generated} generated (read-only)"));
        }
        let counts = painter.text(
            pos2(t.left(), t.bottom() + 3.0),
            Align2::LEFT_TOP,
            counts,
            FontId::proportional(11.5),
            style.text_muted,
        );
        // The tree's country, with a map button.
        if let Some(target) = &self.target {
            let at = Rect::from_min_size(pos2(t.left(), counts.bottom() + 6.0), vec2(320.0, 24.0));
            let picked = ui
                .scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                    ui.horizontal(|ui| {
                        let chip = egui::Button::new(
                            egui::RichText::new(format!(
                                "{}  for {target}",
                                march_studio_ui::icons::MAP_TRIFOLD
                            ))
                            .color(style.text)
                            .size(12.0),
                        )
                        .fill(style.chip_fill)
                        .stroke(Stroke::new(1.0, style.box_border))
                        .corner_radius(style.corner_radius);
                        ui.add(chip)
                            .on_hover_text("The country this tree is for: pick it on the map")
                            .clicked()
                    })
                    .inner
                })
                .inner;
            if picked {
                actions.push(Action::PickTarget);
            }
        }
        // Layout errors.
        if let Some(err) = model.errors.first() {
            let r = Rect::from_center_size(
                pos2(view.center().x, view.top() + 22.0),
                vec2((view.width() - 40.0).min(620.0), 28.0),
            );
            painter.rect_filled(r, style.corner_radius, style.error.gamma_multiply(0.18));
            painter.rect_stroke(
                r,
                style.corner_radius,
                Stroke::new(1.0, style.error),
                StrokeKind::Inside,
            );
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("Layout error: {err} (showing the last good layout)"),
                FontId::proportional(12.0),
                style.text,
            );
        }
        // Toolbar, top right.
        let bar = Rect::from_min_size(view.right_top() + vec2(-196.0, 12.0), vec2(180.0, 26.0));
        let button = |text: &str| {
            egui::Button::new(egui::RichText::new(text).color(style.text).size(12.5))
                .fill(style.box_fill)
                .stroke(Stroke::new(1.0, style.box_border))
                .corner_radius(style.corner_radius)
        };
        let (add, frame) = ui
            .scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let frame = ui
                        .add(button("Frame  F"))
                        .on_hover_text("Show the whole tree");
                    let add = ui
                        .add(button("+ Focus"))
                        .on_hover_text("Add a focus (or double-click empty space)");
                    (add.clicked(), frame.clicked())
                })
                .inner
            })
            .inner;
        if frame {
            self.frame_all(view, model, false);
        }
        if add {
            let x = model
                .nodes
                .iter()
                .filter(|n| n.y == 0)
                .map(|n| n.x + 2)
                .max()
                .unwrap_or(0);
            self.prompt = Some(Prompt {
                cell: (x, 0),
                name: String::new(),
                error: None,
                opened: false,
            });
        }
        // Zoom, bottom right.
        painter.text(
            view.right_bottom() + vec2(-14.0, -10.0),
            Align2::RIGHT_BOTTOM,
            format!("{:.0}%", self.camera.zoom * 100.0),
            FontId::monospace(11.0),
            style.text_muted,
        );
        // Hint line, bottom left.
        let hint = match &self.drag {
            Drag::Move { .. } => self.move_hint(model),
            Drag::Link { .. } => {
                "Release on a focus: it requires this one · hold Ctrl for an OR group".to_owned()
            }
            _ => {
                "Drag to move · drag the dot under a focus onto another to add a prerequisite (Ctrl: OR) · double-click to add · right-click for more".to_owned()
            }
        };
        // Cut with … where the canvas is narrow (the zoom stays readable).
        let mut job =
            LayoutJob::simple_singleline(hint, FontId::proportional(11.5), style.text_muted);
        job.wrap = TextWrapping::truncate_at_width((view.width() - 90.0).max(40.0));
        let galley = painter.layout_job(job);
        painter.galley(
            view.left_bottom() + vec2(16.0, -10.0 - galley.size().y),
            galley,
            style.text_muted,
        );
        // Empty tree.
        if model.nodes.is_empty() {
            painter.text(
                view.center(),
                Align2::CENTER_CENTER,
                "No focuses yet — double-click to add one",
                FontId::proportional(15.0),
                style.text_muted,
            );
        }
        // The anchor offer after a drop.
        if let Some(offer) = self.offer.clone() {
            let now = ui.input(|i| i.time);
            match model.find(&offer.id) {
                Some(i) if now < offer.until => {
                    let n = &model.nodes[i];
                    let r = self.camera.rect_to_screen(view, cell_rect(n.x, n.y));
                    let target = model
                        .find(&offer.target)
                        .map_or(offer.target.clone(), |k| model.nodes[k].name.clone());
                    let text = format!("Anchor {} {target}", offer.anchor.label());
                    let pos = pos2(r.center().x, r.bottom() + 8.0);
                    let area = egui::Area::new(ui.scope_id().with("focus_offer"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pos - vec2(80.0, 0.0))
                        .show(ui.ctx(), |ui| {
                            ui.horizontal(|ui| {
                                let b = ui.add(
                                    egui::Button::new(
                                        egui::RichText::new(text).color(Color32::WHITE).size(12.0),
                                    )
                                    .fill(style.chip_fill)
                                    .corner_radius(style.corner_radius),
                                );
                                let x = ui
                                    .add(
                                        egui::Button::new(march_studio_ui::icons::X)
                                            .frame(false)
                                            .small(),
                                    )
                                    .on_hover_text("Dismiss");
                                (b.clicked(), x.clicked())
                            })
                            .inner
                        });
                    let (take, dismiss) = area.inner;
                    if take {
                        actions.push(Action::Anchor {
                            id: offer.id.clone(),
                            anchor: offer.anchor,
                            target: offer.target.clone(),
                        });
                    }
                    if take || dismiss {
                        self.offer = None;
                    }
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(500));
                }
                _ => self.offer = None,
            }
        }
    }

    fn context_menu(
        &mut self,
        ui: &mut Ui,
        model: &TreeModel,
        actions: &mut Vec<Action>,
        open_prompt: &mut Option<(i32, i32)>,
        confirm: &mut Option<Vec<String>>,
    ) {
        let Some(target) = self.context.clone() else {
            ui.close();
            return;
        };
        let mut done = false;
        match &target {
            ContextTarget::Focus(id) => {
                let Some(i) = model.find(id) else {
                    ui.close();
                    return;
                };
                let n = &model.nodes[i];
                ui.label(egui::RichText::new(&n.label).strong());
                ui.separator();
                if !editable(n) {
                    ui.label(
                        egui::RichText::new("Generated by comptime code, a class or a library")
                            .weak(),
                    );
                    if ui.button("Go to source").clicked() {
                        actions.push(Action::GoToSource(id.clone()));
                        done = true;
                    }
                } else {
                    let hint = model
                        .ir
                        .children
                        .get(n.child)
                        .and_then(|c| c.layout.clone());
                    if ui.button("Pin here (x, y)").clicked() {
                        actions.push(Action::Pin(id.clone()));
                        done = true;
                    }
                    if let Some(h) = &hint {
                        let what = match h {
                            LayoutHint::Offset { .. } => "Reset position (remove offset)",
                            LayoutHint::At { .. } => "Unpin (automatic position)",
                            _ => "Remove anchor (automatic position)",
                        };
                        if ui.button(what).clicked() {
                            actions.push(Action::ClearLayout(id.clone()));
                            done = true;
                        }
                    }
                    // Mutual exclusion with the other selected focus.
                    let others: Vec<usize> =
                        self.selected_indices(model).filter(|&k| k != i).collect();
                    if let [k] = others.as_slice() {
                        let o = &model.nodes[*k];
                        if edits::exclusive(model, i, *k) {
                            if ui
                                .button(format!("Remove mutual exclusion with {}", o.name))
                                .clicked()
                            {
                                actions.push(Action::RemoveExclusive(id.clone(), o.id.clone()));
                                done = true;
                            }
                        } else if model.schema.exclusive_clause.is_some()
                            && ui
                                .button(format!("Make mutually exclusive with {}", o.name))
                                .clicked()
                        {
                            actions.push(Action::SetExclusive(id.clone(), o.id.clone()));
                            done = true;
                        }
                    } else if model.schema.exclusive_clause.is_some() {
                        ui.add_enabled(
                            false,
                            egui::Button::new("Make mutually exclusive (select two)"),
                        );
                    }
                    ui.separator();
                    let ids: Vec<String> = self
                        .selected_indices(model)
                        .filter(|&k| editable(&model.nodes[k]))
                        .map(|k| model.nodes[k].id.clone())
                        .collect();
                    let label = if ids.len() > 1 {
                        format!("Delete {} focuses…", ids.len())
                    } else {
                        "Delete…".to_string()
                    };
                    if ui.button(label).clicked() {
                        *confirm = Some(if ids.is_empty() {
                            vec![id.clone()]
                        } else {
                            ids
                        });
                        done = true;
                    }
                }
            }
            ContextTarget::Edge(e, from, to) => match e.kind {
                EdgeKind::Prerequisite { .. } => {
                    let name = |id: &str| {
                        model
                            .find(id)
                            .map_or(id.to_string(), |k| model.nodes[k].name.clone())
                    };
                    ui.label(format!("{} requires {}", name(to), name(from)));
                    if ui.button("Remove prerequisite").clicked() {
                        actions.push(Action::RemovePrerequisite {
                            child: to.clone(),
                            parent: from.clone(),
                        });
                        done = true;
                    }
                }
                EdgeKind::Exclusive => {
                    if ui.button("Remove mutual exclusion").clicked() {
                        actions.push(Action::RemoveExclusive(from.clone(), to.clone()));
                        done = true;
                    }
                }
            },
            ContextTarget::Empty(cell) => {
                if ui.button("New focus here…").clicked() {
                    *open_prompt = Some(*cell);
                    done = true;
                }
                if ui.button("Frame all (F)").clicked() {
                    self.framed = false;
                    done = true;
                }
            }
        }
        if done {
            self.context = None;
            ui.close();
        }
    }

    fn prompt_ui(&mut self, ctx: &Context, model: &TreeModel, actions: &mut Vec<Action>) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("march_focus_new_prompt")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("New focus");
            ui.label(format!("At x {}, y {}", prompt.cell.0, prompt.cell.1));
            ui.add_space(6.0);
            let edit = ui.add(
                egui::TextEdit::singleline(&mut prompt.name)
                    .hint_text("Name, e.g. Coastal_Forts")
                    .desired_width(f32::INFINITY),
            );
            if !prompt.opened {
                edit.request_focus();
                prompt.opened = true;
            }
            if let Some(err) = &prompt.error {
                ui.colored_label(ui.visuals().error_fg_color, err);
            }
            ui.add_space(6.0);
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal(|ui| {
                let create = ui.button("Create").clicked() || enter;
                if create {
                    match edits::check_new_name(model, prompt.name.trim()) {
                        Ok(()) => {
                            actions.push(Action::NewFocus {
                                name: prompt.name.trim().to_string(),
                                cell: prompt.cell,
                            });
                            close = true;
                        }
                        Err(e) => prompt.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.prompt = None;
        }
    }

    fn confirm_ui(
        &mut self,
        ctx: &Context,
        model: &TreeModel,
        style: &CanvasStyle,
        actions: &mut Vec<Action>,
    ) {
        let Some(ids) = &self.confirm_delete else {
            return;
        };
        let idx: Vec<usize> = ids.iter().filter_map(|id| model.find(id)).collect();
        if idx.is_empty() {
            self.confirm_delete = None;
            return;
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("march_focus_delete")).show(ctx, |ui| {
            ui.set_width(380.0);
            let names: Vec<&str> = idx.iter().map(|&i| model.nodes[i].name.as_str()).collect();
            ui.heading(format!("Delete {}?", names.join(", ")));
            ui.add_space(4.0);
            for &i in &idx {
                ui.label(edits::delete_warning(model, i));
            }
            ui.label(
                egui::RichText::new(
                    "References to it in other focuses (requires, excludes, @layout) are removed too.",
                )
                .weak(),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let del = ui.add(
                    egui::Button::new(egui::RichText::new("Delete").color(Color32::WHITE))
                        .fill(style.error),
                );
                if del.clicked() {
                    actions.push(Action::Delete(ids.clone()));
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.confirm_delete = None;
        }
    }
}

/// Which slot next to another focus `cell` is (for anchoring), if any.
fn neighbour_slot(model: &TreeModel, id: &str, cell: (i32, i32)) -> Option<(Anchor, String)> {
    for anchor in [Anchor::Below, Anchor::RightOf, Anchor::LeftOf] {
        let (dx, dy) = anchor.offset();
        if let Some(n) = model
            .nodes
            .iter()
            .find(|n| n.id != id && (n.x + dx, n.y + dy) == cell)
        {
            return Some((anchor, n.id.clone()));
        }
    }
    None
}

#[derive(Debug, Clone, Copy)]
struct BoxState {
    selected: bool,
    hovered: bool,
    link_target: bool,
    ghost: bool,
}

#[allow(clippy::too_many_arguments)]
fn paint_box(
    painter: &egui::Painter,
    ctx: &Context,
    rect: Rect,
    n: &FocusBox,
    style: &CanvasStyle,
    state: BoxState,
    zoom: f32,
    text_ok: bool,
    icons: &mut dyn IconSource,
) {
    let radius = CornerRadius::same((style.corner_radius as f32 * zoom.clamp(0.5, 1.5)) as u8);
    let alpha = if state.ghost { 0.82 } else { 1.0 };
    if zoom > 0.5 {
        let mut shadow = style.shadow;
        if state.ghost {
            shadow.offset = [0, 10];
            shadow.blur = 24;
        }
        painter.add(shadow.as_shape(rect, radius));
    }
    if state.selected || state.link_target {
        painter.rect_filled(
            rect.expand(5.0 * zoom.max(0.5)),
            radius,
            style.selection_glow,
        );
    }
    let fill = if n.read_only {
        style.box_fill_read_only
    } else if state.hovered || state.link_target {
        style.box_fill_hover
    } else {
        style.box_fill
    };
    painter.rect_filled(rect, radius, fill.gamma_multiply(alpha));
    // Header band (a touch lighter) behind the icon.
    let (border, width) = if state.selected || state.link_target {
        (style.accent, 2.0)
    } else if matches!(n.problem, Some((march_diagnostics::Severity::Error, _))) {
        (style.error, 1.5)
    } else if state.hovered {
        (style.box_border_hover, 1.0)
    } else {
        (style.box_border, 1.0)
    };
    let z = zoom;
    // Icon.
    let icon_rect = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 25.0 * z),
        vec2(46.0, 40.0) * z,
    );
    if z >= 0.3
        && let Some(sprite) = &n.icon
        && let Some(tex) = icons.icon(ctx, sprite)
    {
        let size = tex.size_vec2();
        let scale = (icon_rect.width() / size.x).min(icon_rect.height() / size.y);
        let r = Rect::from_center_size(icon_rect.center(), size * scale);
        painter.image(
            tex.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE.gamma_multiply(if n.read_only { 0.7 } else { alpha }),
        );
    } else if z >= 0.5 {
        // Placeholder emblem.
        painter.circle_stroke(
            icon_rect.center(),
            14.0 * z,
            Stroke::new(1.5 * z, style.text_muted.gamma_multiply(0.6)),
        );
    }
    if text_ok {
        let name_font = FontId::proportional(style.name_size * z);
        let mut job = LayoutJob::single_section(
            n.label.clone(),
            TextFormat::simple(name_font, style.text.gamma_multiply(alpha)),
        );
        job.wrap = TextWrapping {
            max_width: rect.width() - 12.0 * z,
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        job.halign = egui::Align::Center;
        let galley = painter.layout_job(job);
        painter.galley(
            pos2(rect.center().x, rect.top() + 50.0 * z),
            galley,
            style.text,
        );
        let days = format!("{} days", n.days);
        painter.text(
            pos2(rect.center().x, rect.bottom() - 8.0 * z),
            Align2::CENTER_BOTTOM,
            days,
            FontId::proportional(style.days_size * z),
            style.text_muted.gamma_multiply(alpha),
        );
    }
    painter.rect_stroke(rect, radius, Stroke::new(width, border), StrokeKind::Inside);
    // Read-only badge: a folded corner.
    if n.read_only {
        let s = 14.0 * z;
        let tr = rect.right_top();
        painter.add(Shape::convex_polygon(
            vec![tr + vec2(-s, 0.0), tr, tr + vec2(0.0, s)],
            style.text_muted.gamma_multiply(0.5),
            Stroke::NONE,
        ));
    }
    if let Some((sev, _)) = &n.problem {
        let c = if *sev == march_diagnostics::Severity::Error {
            style.error
        } else {
            style.warning
        };
        painter.circle_filled(rect.left_top() + vec2(9.0, 9.0) * z, 4.0 * z.max(0.6), c);
    }
}

fn paint_chip(
    painter: &egui::Painter,
    top_center: Pos2,
    text: &str,
    style: &CanvasStyle,
    c: Color32,
) {
    let galley =
        painter.layout_no_wrap(text.to_string(), FontId::proportional(11.5), Color32::WHITE);
    let r = Rect::from_center_size(
        top_center + vec2(0.0, galley.size().y / 2.0 + 3.0),
        galley.size() + vec2(14.0, 6.0),
    );
    painter.rect_filled(r, style.corner_radius.max(2), c.gamma_multiply(0.92));
    painter.galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

fn dashed_rect(r: Rect, stroke: Stroke, dash: f32) -> Vec<Shape> {
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    Shape::dashed_line(&pts, stroke, dash, dash * 0.6)
}

fn tooltip(ui: &mut Ui, n: &FocusBox, style: &CanvasStyle) {
    ui.set_max_width(280.0);
    ui.label(egui::RichText::new(&n.label).strong().size(14.0));
    ui.label(
        egui::RichText::new(format!(
            "{} · {} days · x {}, y {}",
            n.name, n.days, n.x, n.y
        ))
        .weak()
        .size(11.5),
    );
    if let Some(icon) = &n.icon {
        ui.label(egui::RichText::new(icon).monospace().size(11.0).weak());
    }
    if n.read_only {
        ui.label(
            egui::RichText::new("Generated (comptime code, a class or a library): read-only")
                .color(style.warning),
        );
    }
    if let Some((_, msg)) = &n.problem {
        ui.label(egui::RichText::new(msg).color(style.error));
    }
}
