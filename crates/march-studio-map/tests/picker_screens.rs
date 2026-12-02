//! Screenshots of the map picker for review, written to
//! `target/studio-screens/picker_*.png`. Need a GPU adapter and the
//! installed game, so ignored by default:
//! `cargo test -p march-studio-map --test picker_screens -- --ignored --nocapture`.

use egui::vec2;
use egui_kittest::Harness;
use march_map::Map;
use march_studio_map::picker::Catalog;
use march_studio_map::{MapPicker, MapSpec, PickOutcome, PickerMap, Unavailable};
use march_studio_ui::{PickKind, PickRequest, Picked, Theme, ThemeKind};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn game_map() -> Arc<Map> {
    static MAP: OnceLock<Arc<Map>> = OnceLock::new();
    MAP.get_or_init(|| {
        let pack = Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
        let spec = MapSpec::from_pack(pack).expect("the game is installed");
        spec.load().expect("map loads").map
    })
    .clone()
}

struct App {
    picker: MapPicker,
    map: Option<Arc<Map>>,
    missing: Unavailable,
    outcome: Option<PickOutcome>,
}

fn request(kind: PickKind, current: Option<Picked>, constraint: Option<&str>) -> PickRequest {
    PickRequest {
        kind,
        current,
        constraint: constraint.map(str::to_owned),
        on_pick: Box::new(|_| Vec::new()),
    }
}

fn harness(theme: ThemeKind, picker: MapPicker, map: Option<Arc<Map>>) -> Harness<'static, App> {
    let rs = egui_kittest::wgpu::create_render_state(
        egui_kittest::wgpu::default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    march_studio_map::init(&rs);
    let app = App {
        picker,
        map,
        missing: Unavailable::no_install(),
        outcome: None,
    };
    let mut h = Harness::builder()
        .with_size(vec2(1360.0, 860.0))
        .with_pixels_per_point(1.5)
        .with_context_setup(move |ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(theme).apply(ctx);
        })
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs))
        .build_ui_state(
            |ui, app: &mut App| {
                // Something behind the modal, like the Studio.
                let theme = Theme::current(ui.ctx());
                ui.painter()
                    .rect_filled(ui.max_rect(), 0.0, theme.palette.bg_app);
                if app.outcome.is_some() {
                    return;
                }
                let map = match &app.map {
                    Some(m) => PickerMap::Ready(m),
                    None => PickerMap::Missing(&app.missing),
                };
                app.outcome = app.picker.ui(&ui.ctx().clone(), map);
            },
            app,
        );
    h.run_steps(6);
    h
}

fn shoot(h: &mut Harness<App>, name: &str) {
    h.run_steps(30);
    let img = h.render().expect("render (needs a GPU adapter)");
    let path = out_dir().join(name);
    img.save(&path).unwrap();
    println!("wrote {}", path.display());
}

#[test]
#[ignore = "needs a GPU adapter and the installed game; writes target/studio-screens"]
fn picker_screens() {
    let map = game_map();
    let bel: Vec<u32> = map.country_states("BEL");
    for (theme, tag) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        // One state, the current value preselected, searching.
        let p = MapPicker::open(request(PickKind::State, Some(Picked::State(6)), None));
        let mut h = harness(theme, p, Some(map.clone()));
        h.state_mut().picker.set_query("bra");
        shoot(&mut h, &format!("picker_state_{tag}.png"));

        // One province.
        let first = map.state(6).unwrap().provinces[0];
        let p = MapPicker::open(request(
            PickKind::Province,
            Some(Picked::Province(first)),
            None,
        ));
        let mut h = harness(theme, p, Some(map.clone()));
        h.state_mut().picker.set_query(first.to_string());
        shoot(&mut h, &format!("picker_province_{tag}.png"));

        // A list, restricted to Belgium's states.
        let p = MapPicker::open(request(
            PickKind::States,
            Some(Picked::States(bel.iter().rev().take(3).copied().collect())),
            Some("owner == BEL"),
        ));
        let mut h = harness(theme, p, Some(map.clone()));
        // A refused pick (a Dutch state) shows why.
        let hol = map.country_states("HOL")[0];
        let at = map.state(hol).unwrap().provinces[0];
        h.state_mut().picker.click_province(&map, at);
        shoot(&mut h, &format!("picker_multi_{tag}.png"));

        // No game: a list of what the project uses.
        let src = "event e {\n  effect {\n    transfer(State(6) /* Flanders */, BEL)\n    \
                   annex(State(34) // Wallonia\n    )\n    build(Province(6542) // Brussels\n    )\n  }\n}";
        let p = MapPicker::open(request(
            PickKind::States,
            Some(Picked::States(vec![6])),
            None,
        ))
        .with_fallback(Catalog::from_sources([src]));
        let mut h = harness(theme, p, None);
        shoot(&mut h, &format!("picker_no_install_{tag}.png"));
    }
}
