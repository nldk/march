//! The focus editor on the real document model (`march_edit::Workspace`):
//! a drag on the canvas edits the file, and the next check lays the tree
//! out exactly as the canvas showed it.

mod support;

use egui::{Event, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use march_edit::{DeclInfo, EditError, EditOp, Workspace};
use march_gamepack::GamePack;
use march_sema::CheckOutput;
use march_studio_focus::canvas::{UNIT_X, UNIT_Y, cell_rect};
use march_studio_focus::{FocusHost, FocusTreeView, IconSource, NoIcons};
use march_studio_ui::{Selection, ThemeKind};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::*;

const MOD_TOML: &str = "[mod]\nname = \"M\"\nid = \"m\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

/// The Studio context minus the parts other tracks still own.
struct WsHost {
    ws: Workspace,
    selection: Selection,
    icons: NoIcons,
    errors: Vec<String>,
    picks: Vec<march_studio_ui::PickRequest>,
}

impl FocusHost for WsHost {
    fn pack(&self) -> Arc<dyn GamePack> {
        self.ws.pack().clone()
    }
    fn latest_check(&self) -> Option<(u64, Arc<CheckOutput>)> {
        let s = self.ws.latest_check()?;
        Some((s.version, s.output.clone()?))
    }
    fn decls(&self) -> Vec<DeclInfo> {
        self.ws.decls()
    }
    fn doc_version(&self, file: &Path) -> Option<u64> {
        self.ws.document(file).map(|d| d.version)
    }
    fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        self.ws.apply(op)
    }
    fn request_check(&mut self) {
        self.ws.request_check();
    }
    fn selection(&self) -> Selection {
        self.selection.clone()
    }
    fn set_selection(&mut self, selection: Selection) {
        self.selection = selection;
    }
    fn theme(&self) -> ThemeKind {
        ThemeKind::Wartime
    }
    fn icons(&mut self) -> &mut dyn IconSource {
        &mut self.icons
    }
    fn error(&mut self, message: String) {
        self.errors.push(message);
    }
    fn tree_target(
        &self,
        tree: &march_edit::DeclPath,
    ) -> Option<(String, march_studio_focus::target::TreeTarget)> {
        march_studio_focus::target::of_workspace(&self.ws, tree)
    }
    fn request_pick(&mut self, req: march_studio_ui::PickRequest) {
        self.picks.push(req);
    }
}

type State = (FocusTreeView, WsHost);

fn wait_current(ws: &Workspace) {
    let end = Instant::now() + Duration::from_secs(120);
    while !ws.check_is_current() {
        assert!(Instant::now() < end, "check did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open(file: &str, tree: &str) -> (tempfile::TempDir, Harness<'static, State>) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("mod.toml"), MOD_TOML).unwrap();
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join(FILE), example(file)).unwrap();
    let mut ws = Workspace::open(tmp.path(), Arc::new(pack())).unwrap();
    ws.set_game_source(march_driver::GameSource::Install(None));
    ws.request_check();
    wait_current(&ws);
    let host = WsHost {
        ws,
        selection: Selection::None,
        icons: NoIcons,
        errors: Vec::new(),
        picks: Vec::new(),
    };
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 700.0))
        // The map icon of the country chip (the Studio installs its font).
        .allow_missing_glyphs()
        .build_ui_state(
            |ui, (view, host): &mut State| view.show(ui, host),
            (FocusTreeView::new(tree_path(tree)), host),
        );
    h.step();
    h.step();
    (tmp, h)
}

fn center(h: &Harness<State>, name: &str) -> Pos2 {
    let view = &h.state().0;
    let n = view
        .model()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap();
    view.canvas()
        .camera
        .rect_to_screen(view.canvas().view, cell_rect(n.x, n.y))
        .center()
}

fn positions(h: &Harness<State>) -> Vec<(String, i32, i32)> {
    let m = h.state().0.model().unwrap();
    m.nodes.iter().map(|n| (n.name.clone(), n.x, n.y)).collect()
}

#[test]
fn drag_edits_the_file_and_the_check_agrees() {
    let (_tmp, mut h) = open("focus_tree_basic.march", "Belgium");
    let from = center(&h, "Alliance");
    let z = h.state().0.canvas().camera.zoom;
    let to = from + vec2(2.0 * UNIT_X * z, UNIT_Y * z);
    for (pos, pressed) in [(from, true), (to, false)] {
        if !pressed {
            for k in 1..=6 {
                h.hover_at(from + (to - from) * (k as f32 / 6.0));
                h.step();
            }
        } else {
            h.hover_at(from);
            h.step();
        }
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.step();
    assert!(h.state().1.errors.is_empty(), "{:?}", h.state().1.errors);
    let text = &h.state().1.ws.document(Path::new(FILE)).unwrap().text;
    assert!(
        text.contains("@layout(dx: 2, dy: 1)\n    focus Alliance"),
        "{text}"
    );
    // Untouched text is byte-identical.
    assert!(text.starts_with(&example("focus_tree_basic.march")[..200]));
    let shown = positions(&h);

    wait_current(&h.state().1.ws);
    h.step();
    h.step();
    assert_eq!(
        positions(&h),
        shown,
        "the checked layout equals what the canvas showed"
    );
    assert!(shown.contains(&("Alliance".into(), 6, 2)));
}

#[test]
fn generated_focuses_are_read_only_with_workspace_decls() {
    let (_tmp, h) = open("class_branch.march", "BelgiumIndustry");
    let m = h.state().0.model().unwrap();
    let editable: Vec<&str> = m
        .nodes
        .iter()
        .filter(|n| !n.read_only)
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(editable, ["Industry"]);
    assert_eq!(m.nodes.len(), 6);
}

/// Applies `ops` to the workspace, re-checks, and returns the rebuilt model.
fn apply_and_recheck(
    h: &mut Harness<'static, State>,
    ops: Vec<EditOp>,
) -> march_studio_focus::model::TreeModel {
    let host = &mut h.state_mut().1;
    for op in ops {
        host.ws.apply(op).unwrap();
    }
    host.ws.request_check();
    wait_current(&host.ws);
    let out = host.ws.latest_check().unwrap().output.clone().unwrap();
    let pack = host.ws.pack().clone();
    march_studio_focus::model::TreeModel::build(
        &tree_path("Belgium"),
        &out,
        &host.ws.decls(),
        &*pack,
    )
    .unwrap()
}

#[test]
fn every_edit_kind_round_trips_through_the_compiler() {
    use march_studio_focus::edits;
    let (_tmp, mut h) = open("focus_tree_basic.march", "Belgium");
    let pack = h.state().1.ws.pack().clone();
    let mut m = h.state().0.model().unwrap().clone();
    let idx = |m: &march_studio_focus::model::TreeModel, n: &str| {
        m.nodes.iter().position(|x| x.name == n).unwrap()
    };
    let pos = |m: &march_studio_focus::model::TreeModel| -> Vec<(String, i32, i32)> {
        m.nodes.iter().map(|n| (n.name.clone(), n.x, n.y)).collect()
    };
    let edges = |m: &march_studio_focus::model::TreeModel| m.edges.clone();

    let mut ops = vec![edits::new_focus(&mut m, &*pack, "Coastal_Forts", (8, 2)).unwrap()];
    let (cf, ind) = (idx(&m, "Coastal_Forts"), idx(&m, "Industry"));
    ops.push(edits::add_prerequisite(&mut m, &*pack, cf, ind, false).unwrap());
    let (f, a) = (idx(&m, "Fortify"), idx(&m, "Alliance"));
    ops.push(edits::add_prerequisite(&mut m, &*pack, f, a, true).unwrap());
    let fac = idx(&m, "Factories");
    ops.push(edits::set_exclusive(&mut m, &*pack, fac, cf).unwrap());
    ops.extend(edits::move_to(&mut m, &*pack, &[(fac, (0, 3))]).unwrap());
    let neu = idx(&m, "Neutrality");
    ops.push(edits::pin_here(&mut m, &*pack, neu).unwrap());
    let checked = apply_and_recheck(&mut h, ops);
    let text = h
        .state()
        .1
        .ws
        .document(Path::new(FILE))
        .unwrap()
        .text
        .clone();
    assert_eq!(pos(&checked), pos(&m), "{text}");
    assert_eq!(edges(&checked), edges(&m), "{text}");

    let n = idx(&m, "Neutrality");
    let ops = edits::delete_focus(&mut m, &*pack, n).unwrap();
    let checked = apply_and_recheck(&mut h, ops);
    let text = h
        .state()
        .1
        .ws
        .document(Path::new(FILE))
        .unwrap()
        .text
        .clone();
    assert!(!text.contains("Neutrality"), "{text}");
    assert_eq!(pos(&checked), pos(&m), "{text}");
    assert_eq!(edges(&checked), edges(&m), "{text}");
}

#[test]
fn country_chip_asks_the_map_for_the_tree_country() {
    use egui_kittest::kittest::Queryable;
    let (_tmp, mut h) = open("focus_tree_basic.march", "Belgium");
    h.get_by_label_contains("for BEL").click();
    h.step();
    h.step();
    let req = h.state_mut().1.picks.pop().expect("a picker request");
    assert_eq!(req.kind, march_studio_ui::PickKind::Country);
    assert_eq!(
        req.current,
        Some(march_studio_ui::Picked::Country("BEL".into()))
    );
    let ops = (req.on_pick)(&march_studio_ui::Picked::Country("HOL".into()));
    let host = &mut h.state_mut().1;
    for op in ops {
        host.ws.apply(op).unwrap();
    }
    let text = &host.ws.document(Path::new(FILE)).unwrap().text;
    let want = example("focus_tree_basic.march").replacen("for BEL", "for HOL", 1);
    assert_eq!(text, &want);
}
