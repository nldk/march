//! 🗺️ buttons: State / Province / Country values ask the map picker,
//! preselecting the current value, and the pick is written back with its
//! name comment. Screenshots (ignored: need a GPU) go to
//! `target/studio-screens/`.

mod common;

use common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::{DeclPath, EditOp};
use march_studio_inspector::model::lexicon::Lexicon;
use march_studio_inspector::model::rows::{Mode, Row, parse_block};
use march_studio_inspector::{ConditionList, EffectList, Inspector};
use march_studio_ui::pick::with_names;
use march_studio_ui::{PickKind, Picked, ThemeKind};
use std::path::{Path, PathBuf};

const FILE: &str = "crisis.march";
const EVENT: &str = "event Crisis for Country BEL {
    title = \"Crisis\"
    when (tag(BEL) && stability > 5%)
    option \"Join\" {
        addToFaction(HOL)
        addVictoryPoints(province: Province(6555), value: 5)
        politicalPower += 5
    }
}
";

fn option() -> DeclPath {
    path(FILE, &[("event", "Crisis"), ("option", "Join")])
}

fn event() -> DeclPath {
    path(FILE, &[("event", "Crisis")])
}

fn framed(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let installed = ui.data(|d| d.get_temp::<bool>(egui::Id::unique("fonts")));
    if installed.is_none() {
        march_studio_ui::install_fonts(ui.ctx());
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("fonts"), true));
    }
    let fill = ui.visuals().panel_fill;
    egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            add(ui);
        });
}

/// Draws `add` with `env`, clicks the button labelled `label`.
fn click(env: &mut FakeEnv, label: &str, mut add: impl FnMut(&mut egui::Ui, &mut FakeEnv)) {
    let mut harness = Harness::builder()
        .with_accessibility_check(false)
        .with_size(egui::vec2(560.0, 700.0))
        .build_ui(|ui| framed(ui, |ui| add(ui, env)));
    harness.run();
    // The first such button (the Inspector's `for` row comes first).
    harness.get_all_by_label(label).next().unwrap().click();
    harness.run();
}

fn text_of(op: &EditOp) -> &str {
    match op {
        EditOp::SetBlock { body: Some(t), .. }
        | EditOp::SetField { value: Some(t), .. }
        | EditOp::SetClause { expr: Some(t), .. }
        | EditOp::ReplaceText { text: t, .. } => t,
        o => panic!("{o:?}"),
    }
}

#[test]
fn effect_argument_asks_for_a_country_and_writes_its_name() {
    let mut env = FakeEnv::new(FILE, EVENT);
    click(&mut env, "Pick a country on the map", |ui, env| {
        EffectList::ui_env(ui, env, &option(), "body")
    });
    // Nothing written yet: the picker decides.
    assert!(env.ops.is_empty(), "{:?}", env.ops);
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    assert_eq!(env.picks.len(), 1);
    let req = env.picks.remove(0);
    assert_eq!(req.kind, PickKind::Country);
    assert_eq!(req.current, Some(Picked::Country("HOL".into())));
    assert_eq!(req.constraint, None);
    let ops = with_names(&benelux_names(), || {
        (req.on_pick)(&Picked::Country("BEL".into()))
    });
    assert_eq!(
        ops,
        vec![EditOp::SetBlock {
            decl: option(),
            block: "body".into(),
            body: Some(
                "addToFaction(BEL /* Belgium */)\naddVictoryPoints(province: Province(6555), value: 5)\npoliticalPower += 5"
                    .into()
            ),
        }]
    );
}

#[test]
fn province_argument_preselects_the_province() {
    let mut env = FakeEnv::new(FILE, EVENT);
    click(&mut env, "Pick a province on the map", |ui, env| {
        EffectList::ui_env(ui, env, &option(), "body")
    });
    let req = env.picks.remove(0);
    assert_eq!(req.kind, PickKind::Province);
    assert_eq!(req.current, Some(Picked::Province(6555)));
    let ops = with_names(&benelux_names(), || (req.on_pick)(&Picked::Province(6555)));
    assert!(
        text_of(&ops[0]).contains(
            "addVictoryPoints(province: Province(6555) /* Brabant, province 6555 */, value: 5)"
        ),
        "{ops:?}"
    );
}

#[test]
fn condition_clause_asks_for_a_country() {
    let mut env = FakeEnv::new(FILE, EVENT);
    click(&mut env, "Pick a country on the map", |ui, env| {
        ConditionList::ui_env(ui, env, &event(), "when")
    });
    let req = env.picks.remove(0);
    assert_eq!(req.kind, PickKind::Country);
    assert_eq!(req.current, Some(Picked::Country("BEL".into())));
    let ops = with_names(&benelux_names(), || {
        (req.on_pick)(&Picked::Country("HOL".into()))
    });
    assert_eq!(
        ops,
        vec![EditOp::SetClause {
            decl: event(),
            clause: "when".into(),
            expr: Some("tag(HOL /* Holland */) && stability > 5%".into()),
        }]
    );
}

/// A scope comparison (targeted decisions): its country on the right asks
/// the picker and is written back with its name.
#[test]
fn scope_comparison_asks_for_a_country() {
    let text = "event Crisis for Country BEL {\n    title = \"Crisis\"\n    when (owner == BEL && stability > 5%)\n}\n";
    let mut env = FakeEnv::new(FILE, text);
    click(&mut env, "Pick a country on the map", |ui, env| {
        ConditionList::ui_env(ui, env, &event(), "when")
    });
    let req = env.picks.remove(0);
    assert_eq!(req.kind, PickKind::Country);
    assert_eq!(req.current, Some(Picked::Country("BEL".into())));
    let ops = with_names(&benelux_names(), || {
        (req.on_pick)(&Picked::Country("HOL".into()))
    });
    assert_eq!(
        ops,
        vec![EditOp::SetClause {
            decl: event(),
            clause: "when".into(),
            expr: Some("owner == HOL /* Holland */ && stability > 5%".into()),
        }]
    );
}

#[test]
fn for_target_asks_for_a_country() {
    let mut env = FakeEnv::new(FILE, EVENT);
    env.selection = Some(event());
    let mut insp = Inspector::new();
    click(&mut env, "Pick a country on the map", |ui, env| {
        insp.ui_env(ui, env)
    });
    let req = env.picks.remove(0);
    assert_eq!(req.kind, PickKind::Country);
    assert_eq!(req.current, Some(Picked::Country("BEL".into())));
    let ops = with_names(&benelux_names(), || {
        (req.on_pick)(&Picked::Country("HOL".into()))
    });
    let mut text = EVENT.to_owned();
    let EditOp::ReplaceText {
        start,
        end,
        text: t,
        ..
    } = &ops[0]
    else {
        panic!("{ops:?}")
    };
    text.replace_range(*start as usize..*end as usize, t);
    // `{` follows on the line: a block comment.
    assert!(
        text.starts_with("event Crisis for Country HOL /* Holland */ {\n"),
        "{text}"
    );
}

/// The Inspector shows names of what values hold, and only geographic
/// values get a 🗺️ button.
#[test]
fn names_next_to_values_and_no_button_elsewhere() {
    let mut env = FakeEnv::new(FILE, EVENT);
    env.selection = Some(event());
    let mut insp = Inspector::new();
    let mut harness = Harness::builder()
        .with_accessibility_check(false)
        .with_size(egui::vec2(560.0, 1400.0))
        .build_ui(|ui| framed(ui, |ui| insp.ui_env(ui, &mut env)));
    harness.run();
    for name in ["Belgium", "Holland", "Brabant, province 6555"] {
        assert!(
            harness.query_all_by_label_contains(name).next().is_some(),
            "no chip {name}"
        );
    }
    // The for target, `tag(BEL)`, `addToFaction(HOL)`, the province.
    assert_eq!(harness.query_all_by_label_contains("on the map").count(), 4);
    drop(harness);
    // A focus tree has no geographic values.
    let text = std::fs::read_to_string(examples_dir().join("focus_tree_basic.march")).unwrap();
    let mut env = FakeEnv::new("focus_tree_basic.march", &text);
    env.selection = Some(path(
        "focus_tree_basic.march",
        &[("focusTree", "Belgium"), ("focus", "Industry")],
    ));
    let mut insp = Inspector::new();
    let mut harness = Harness::builder()
        .with_accessibility_check(false)
        .with_size(egui::vec2(560.0, 1400.0))
        .build_ui(|ui| framed(ui, |ui| insp.ui_env(ui, &mut env)));
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("on the map")
            .next()
            .is_none()
    );
}

/// Through the real workspace and the Studio's picker: the request lands
/// on `cx.picker`; the edits it returns apply and the rows stay rows.
#[test]
fn studio_picker_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("mod.toml"), MOD_TOML).unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src").join(FILE), EVENT).unwrap();
    let pack: std::sync::Arc<dyn march_gamepack::GamePack> =
        std::sync::Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
    let mut ws = march_edit::Workspace::open(dir.path(), pack).unwrap();
    ws.set_game_source(march_driver::GameSource::Install(None));
    let file = PathBuf::from("src").join(FILE);
    let decl = DeclPath {
        file: file.clone(),
        segments: option().segments,
    };
    let mut selection = march_studio_ui::Selection::None;
    let theme = march_studio_ui::Theme::get(ThemeKind::Wartime);
    let mut sprites = march_studio_ui::SpriteCache::new(None, dir.path().to_owned());
    let mut toasts = march_studio_ui::Toasts::default();
    let mut picker = march_studio_ui::Picker::default();
    let mut highlight = march_studio_ui::MapHighlight::default();
    {
        let mut harness = Harness::builder()
            .with_accessibility_check(false)
            .with_size(egui::vec2(560.0, 700.0))
            .build_ui(|ui| {
                let mut cx = march_studio_ui::StudioCtx {
                    ws: &mut ws,
                    selection: &mut selection,
                    theme: &theme,
                    sprites: &mut sprites,
                    toasts: &mut toasts,
                    picker: &mut picker,
                    highlight: &mut highlight,
                };
                framed(ui, |ui| EffectList::ui(ui, &mut cx, &decl, "body"));
            });
        harness.run();
        harness.get_by_label("Pick a country on the map").click();
        harness.run();
    }
    let req = picker.take().expect("a pick request");
    assert_eq!(req.kind, PickKind::Country);
    let ops = with_names(&benelux_names(), || {
        (req.on_pick)(&Picked::Country("BEL".into()))
    });
    for op in ops {
        ws.apply(op).unwrap();
    }
    let text = ws.document(Path::new(&file)).unwrap().text.clone();
    assert!(
        text.contains("        addToFaction(BEL /* Belgium */)\n"),
        "{text}"
    );
    // The row is still a row, with the value and its name.
    let lex = Lexicon::new(ws.pack().data());
    let items = parse_block(
        "addToFaction(BEL /* Belgium */)\npoliticalPower += 5",
        Mode::Effect,
        &lex,
    );
    assert!(
        matches!(&items[0].row, Row::Call { args, .. } if args[0].value == "BEL /* Belgium */")
    );
}

/// Picking again replaces the name comment written by the last pick (no
/// stale name left behind), through the real workspace.
#[test]
fn picking_again_replaces_the_name() {
    let mut env = WsEnv::new(FILE, EVENT);
    let decl = DeclPath {
        file: PathBuf::from("src").join(FILE),
        segments: event().segments,
    };
    for (tag, name) in [("HOL", "Holland"), ("BEL", "Belgium")] {
        let mut text = None;
        let ops = {
            let mut fake = FakeEnv::new(FILE, &env.text(&format!("src/{FILE}")));
            click(&mut fake, "Pick a country on the map", |ui, e| {
                ConditionList::ui_env(ui, e, &event(), "when")
            });
            let req = fake.picks.remove(0);
            with_names(&benelux_names(), || {
                (req.on_pick)(&Picked::Country(tag.into()))
            })
        };
        for op in ops {
            let op = match op {
                EditOp::SetClause { clause, expr, .. } => EditOp::SetClause {
                    decl: decl.clone(),
                    clause,
                    expr,
                },
                o => o,
            };
            march_studio_inspector::InspectorEnv::apply(&mut env, op).unwrap();
            text = Some(env.text(&format!("src/{FILE}")));
        }
        let text = text.unwrap();
        assert!(
            text.contains(&format!(
                "    when (tag({tag} /* {name} */) && stability > 5%)\n"
            )),
            "{text}"
        );
    }
}

const LOOP: &str = "event Coast for Country BEL {
    title = \"Coast\"
    immediate {
        for (s in states where (s.owner == BEL && s.coastal)) {
            s.infrastructure += 1
        }
    }
}
";

fn loop_preview() -> march_studio_ui::map_highlight::FilterPreview {
    let start = LOOP.find("for (").unwrap() as u32;
    march_studio_ui::map_highlight::FilterPreview {
        highlight: march_studio_ui::map_highlight::Highlight::new(Picked::States(vec![6, 34])),
        span: start..start + 100,
        var: "s".into(),
        filter: "s.owner == BEL && s.coastal".into(),
    }
}

/// A compile-time `for … where` loop row shows what its filter selects;
/// hovering the badge highlights it, "Show on map" also shows the map.
#[test]
fn loop_rows_preview_their_filter() {
    let mut env = FakeEnv::new(FILE, LOOP);
    env.previews.push(loop_preview());
    let decl = path(FILE, &[("event", "Coast")]);
    {
        let mut harness = Harness::builder()
            .with_accessibility_check(false)
            .with_size(egui::vec2(560.0, 400.0))
            .build_ui(|ui| {
                framed(ui, |ui| {
                    EffectList::ui_env(ui, &mut env, &decl, "immediate")
                })
            });
        harness.run();
        assert!(harness.query_by_label_contains("2 states match").is_some());
        harness.get_by_label_contains("2 states match").hover();
        harness.run();
        harness.get_by_label_contains("Show on map").click();
        harness.run();
    }
    assert!(env.ops.is_empty(), "{:?}", env.ops);
    let shows: Vec<bool> = env.highlights.iter().map(|(_, s)| *s).collect();
    assert!(shows.contains(&false), "{shows:?}");
    assert!(shows.contains(&true), "{shows:?}");
    assert!(
        env.highlights
            .iter()
            .all(|(h, _)| h.objects == Picked::States(vec![6, 34]))
    );
    // No preview for this loop: no badge.
    let mut env = FakeEnv::new(FILE, LOOP);
    let mut harness = Harness::builder()
        .with_accessibility_check(false)
        .with_size(egui::vec2(560.0, 400.0))
        .build_ui(|ui| {
            framed(ui, |ui| {
                EffectList::ui_env(ui, &mut env, &decl, "immediate")
            })
        });
    harness.run();
    assert!(harness.query_by_label_contains("Show on map").is_none());
}

/// Through the Studio: the loop's preview comes from the latest check
/// (`map_highlight::filter_preview`) and lands on `cx.highlight`.
#[test]
fn studio_loop_preview_reaches_the_map_highlight() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("mod.toml"), MOD_TOML).unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src").join(FILE), LOOP).unwrap();
    let pack: std::sync::Arc<dyn march_gamepack::GamePack> =
        std::sync::Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
    let mut ws = march_edit::Workspace::open(dir.path(), pack).unwrap();
    ws.set_game_source(march_driver::GameSource::Install(None));
    ws.request_check();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !(ws.check_is_current() && ws.latest_check().is_some()) {
        assert!(std::time::Instant::now() < end, "check did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let decl = DeclPath {
        file: PathBuf::from("src").join(FILE),
        segments: vec![("event".into(), "Coast".into())],
    };
    let mut selection = march_studio_ui::Selection::None;
    let theme = march_studio_ui::Theme::get(ThemeKind::Wartime);
    let mut sprites = march_studio_ui::SpriteCache::new(None, dir.path().to_owned());
    let mut toasts = march_studio_ui::Toasts::default();
    let mut picker = march_studio_ui::Picker::default();
    let mut highlight = march_studio_ui::MapHighlight::default();
    {
        let mut harness = Harness::builder()
            .with_accessibility_check(false)
            .with_size(egui::vec2(560.0, 400.0))
            .build_ui(|ui| {
                let mut cx = march_studio_ui::StudioCtx {
                    ws: &mut ws,
                    selection: &mut selection,
                    theme: &theme,
                    sprites: &mut sprites,
                    toasts: &mut toasts,
                    picker: &mut picker,
                    highlight: &mut highlight,
                };
                framed(ui, |ui| EffectList::ui(ui, &mut cx, &decl, "immediate"));
            });
        harness.run();
        // No install: nothing matches, but the loop is previewed.
        harness.get_by_label_contains("Show on map").click();
        harness.run();
    }
    let h = highlight.get().expect("a highlight");
    assert_eq!(h.objects, Picked::States(vec![]));
    assert!(highlight.take_show());
}

fn screens_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const PICKED: &str = "event Crisis for Country BEL /* Belgium */ {
    title = \"Crisis\"
    when (tag(BEL /* Belgium */) && stability > 5%)
    option \"Join\" {
        addToFaction(HOL /* Holland */)
        addVictoryPoints(province: Province(6555) /* Brabant, province 6555 */, value: 5)
        giveResourceRights(receiver: GER, state: State(6))
        politicalPower += 5
    }
}
";

#[test]
#[ignore = "needs a GPU; writes target/studio-screens/*.png"]
fn pick_button_screenshots() {
    for (theme, kind) in [("wartime", ThemeKind::Wartime), ("slate", ThemeKind::Slate)] {
        let mut env = FakeEnv::new(FILE, PICKED);
        env.selection = Some(event());
        let mut insp = Inspector::new();
        let mut harness = Harness::builder()
            .with_accessibility_check(false)
            .with_size(egui::vec2(520.0, 900.0))
            .with_pixels_per_point(1.5)
            .wgpu()
            .build_ui(|ui| {
                march_studio_ui::Theme::get(kind).apply(ui.ctx());
                framed(ui, |ui| insp.ui_env(ui, &mut env));
            });
        harness.run();
        let img = harness.render().expect("render");
        img.save(screens_dir().join(format!("inspector-pick-{theme}.png")))
            .unwrap();
        drop(harness);
        // The option's effect rows.
        let mut harness = Harness::builder()
            .with_accessibility_check(false)
            .with_size(egui::vec2(520.0, 300.0))
            .with_pixels_per_point(1.5)
            .wgpu()
            .build_ui(|ui| {
                march_studio_ui::Theme::get(kind).apply(ui.ctx());
                framed(ui, |ui| EffectList::ui_env(ui, &mut env, &option(), "body"));
            });
        harness.run();
        let img = harness.render().expect("render");
        img.save(screens_dir().join(format!("inspector-pick-rows-{theme}.png")))
            .unwrap();
        drop(harness);
        // A compile-time loop with its filter preview.
        let mut env = FakeEnv::new(FILE, LOOP);
        env.previews.push(loop_preview());
        let decl = path(FILE, &[("event", "Coast")]);
        let mut harness = Harness::builder()
            .with_accessibility_check(false)
            .with_size(egui::vec2(520.0, 160.0))
            .with_pixels_per_point(1.5)
            .wgpu()
            .build_ui(|ui| {
                march_studio_ui::Theme::get(kind).apply(ui.ctx());
                framed(ui, |ui| {
                    EffectList::ui_env(ui, &mut env, &decl, "immediate")
                });
            });
        harness.run();
        let img = harness.render().expect("render");
        img.save(screens_dir().join(format!("inspector-filter-{theme}.png")))
            .unwrap();
    }
}
