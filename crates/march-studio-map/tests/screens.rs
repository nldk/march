//! Screenshots of the map view for review, written to
//! `target/studio-screens/`, plus the GPU frame-time measurement. Need a GPU
//! adapter and the installed game, so ignored by default:
//! `cargo test -p march-studio-map --test screens -- --ignored --nocapture`.

use egui::{Pos2, pos2, vec2};
use egui_kittest::Harness;
use march_studio_map::{Loaded, MapMode, MapSpec, MapView};
use march_studio_ui::{Theme, ThemeKind};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The installed game's map, loaded once for every screenshot.
fn loaded() -> &'static Loaded {
    static LOADED: OnceLock<Loaded> = OnceLock::new();
    LOADED.get_or_init(|| {
        let pack = Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
        let spec = MapSpec::from_pack(pack).expect("the game is installed");
        let l = spec.load().expect("map loads");
        println!("map loaded in {:?} ({:?})", l.took, l.status);
        l
    })
}

fn view() -> MapView {
    let l = loaded();
    let mut v = MapView::with_loaded(Loaded {
        map: l.map.clone(),
        look: l.look.clone(),
        status: l.status,
        took: l.took,
    });
    let pack = Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
    v.set_flag_source(MapSpec::from_pack(pack).unwrap().flags());
    // What the Studio's pack info says for this game.
    v.set_infrastructure(Some("infrastructure".into()));
    v
}

fn harness(theme: ThemeKind, view: MapView) -> Harness<'static, MapView> {
    let rs = egui_kittest::wgpu::create_render_state(
        egui_kittest::wgpu::default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    march_studio_map::init(&rs);
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 760.0))
        .with_pixels_per_point(1.5)
        .with_theme(egui::Theme::Dark)
        .with_context_setup(move |ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(theme).apply(ctx);
        })
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs))
        .build_ui_state(|ui, v: &mut MapView| v.show(ui), view);
    h.run_steps(3);
    h
}

/// A place to look at: map centre and zoom.
#[derive(Clone, Copy)]
struct Shot {
    center: Pos2,
    zoom: f32,
}

fn state_center(v: &MapView, id: u32) -> Pos2 {
    let map = v.map().unwrap();
    let [x, y] = map.state_label(id).unwrap();
    pos2(x as f32, y as f32)
}

fn place(h: &mut Harness<MapView>, shot: Shot) {
    {
        let cam = h.state_mut().camera_mut();
        cam.center = shot.center.to_vec2();
        cam.zoom = shot.zoom;
        // Ease to where it already is (no motion left).
        let view = egui::Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0));
        cam.fit(
            view,
            egui::Rect::from_center_size(
                shot.center,
                vec2(1280.0 - 80.0, 760.0 - 80.0) / shot.zoom,
            ),
            true,
        );
    }
    h.run_steps(3);
}

fn shoot(h: &mut Harness<MapView>, name: &str) {
    h.run_steps(2);
    let img = h.render().expect("render (needs a GPU adapter)");
    let path = out_dir().join(name);
    img.save(&path).unwrap();
    println!("wrote {}", path.display());
}

fn europe(v: &MapView) -> Shot {
    let a = state_center(v, 6); // Belgium
    Shot {
        center: a + vec2(150.0, 120.0),
        zoom: 0.75,
    }
}

fn benelux(v: &MapView) -> Shot {
    Shot {
        center: state_center(v, 6) + vec2(20.0, 10.0),
        zoom: 5.0,
    }
}

#[test]
#[ignore = "needs a GPU adapter and the installed game; writes target/studio-screens"]
fn screens() {
    for (theme, tag) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        for mode in MapMode::ALL {
            let mut h = harness(theme, view());
            h.state_mut().set_mode(mode);
            h.state_mut().game_look = false;
            let shot = europe(h.state());
            place(&mut h, shot);
            let name = mode.name().to_lowercase().replace(' ', "_");
            shoot(&mut h, &format!("map_{name}_{tag}.png"));
            let game_look_shot = matches!(
                mode,
                MapMode::Political | MapMode::Terrain | MapMode::Supply
            );
            if game_look_shot && h.state().has_game_look() {
                h.state_mut().game_look = true;
                shoot(&mut h, &format!("map_{name}_game_{tag}.png"));
            }
        }
        // The whole world, the game's look when there is one.
        let mut h = harness(theme, view());
        h.run_steps(2);
        shoot(&mut h, &format!("map_world_{tag}.png"));
        // Close up: state names, a selected state and the hover card.
        let mut h = harness(theme, view());
        let shot = benelux(h.state());
        place(&mut h, shot);
        h.state_mut().select_state(6);
        let hover = h
            .state()
            .province_on_screen(h.state().map().unwrap().state(7).unwrap().provinces[0]);
        if let Some(p) = hover {
            h.hover_at(p);
        }
        shoot(&mut h, &format!("map_closeup_{tag}.png"));
    }
}

#[test]
#[ignore = "needs a GPU adapter and the installed game"]
fn frame_time() {
    let mut h = harness(ThemeKind::Wartime, view());
    let shot = europe(h.state());
    place(&mut h, shot);
    // CPU side of a frame (input, picking, labels, overlays).
    let n = 60;
    let start = Instant::now();
    for i in 0..n {
        h.hover_at(pos2(300.0 + i as f32 * 5.0, 300.0));
        h.step();
    }
    let cpu = start.elapsed() / n;
    // Whole frames including the GPU and reading the image back.
    let start = Instant::now();
    for _ in 0..10 {
        h.state_mut().camera_mut().pan_by(vec2(20.0, 0.0));
        h.step();
        h.render().unwrap();
    }
    let gpu = start.elapsed() / 10;
    println!("frame: CPU {cpu:?}, CPU + GPU + readback {gpu:?}");
    // Zoomed in, where shapes are smoothed (a different shader path).
    let center = state_center(h.state(), 6);
    place(&mut h, Shot { center, zoom: 14.0 });
    let start = Instant::now();
    for _ in 0..10 {
        h.state_mut().camera_mut().pan_by(vec2(20.0, 0.0));
        h.step();
        h.render().unwrap();
    }
    let close = start.elapsed() / 10;
    println!("zoomed in (smoothed): CPU + GPU + readback {close:?}");
    assert!(
        cpu.as_secs_f64() < 1.0 / 60.0,
        "CPU side of a frame {cpu:?}"
    );
}

/// Track F review shots: high-zoom borders, country labels and the hover
/// card's flag, named `f_<what>_<theme>_<MARCH_SHOT_TAG or "after">.png`.
#[test]
#[ignore = "needs a GPU adapter and the installed game; writes target/studio-screens"]
fn polish_screens() {
    let suffix = std::env::var("MARCH_SHOT_TAG").unwrap_or_else(|_| "after".into());
    for (theme, tag) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        // Borders close up: the Scheldt estuary and the Dutch coast.
        for (zoom, game_look) in [(6.0, false), (14.0, false), (14.0, true)] {
            let mut h = harness(theme, view());
            h.state_mut().game_look = game_look;
            let center = state_center(h.state(), 6) + vec2(-6.0, -22.0);
            place(&mut h, Shot { center, zoom });
            let look = if game_look { "_game" } else { "" };
            shoot(
                &mut h,
                &format!("f_borders_z{zoom}{look}_{tag}_{suffix}.png"),
            );
        }
        // Country labels over Europe, North Africa and the Middle East.
        let mut h = harness(theme, view());
        let center = state_center(h.state(), 6) + vec2(250.0, 320.0);
        place(&mut h, Shot { center, zoom: 0.55 });
        shoot(&mut h, &format!("f_labels_{tag}_{suffix}.png"));
        let mut h = harness(theme, view());
        h.run_steps(2);
        shoot(&mut h, &format!("f_labels_world_{tag}_{suffix}.png"));
        // The hover card (owner's flag) over Germany.
        let mut h = harness(theme, view());
        let shot = europe(h.state());
        place(&mut h, shot);
        let berlin = h.state().map().unwrap().state(64).unwrap().provinces[0];
        if let Some(p) = h.state().province_on_screen(berlin) {
            h.hover_at(p);
        }
        shoot(&mut h, &format!("f_card_{tag}_{suffix}.png"));
    }
}

#[test]
#[ignore = "needs a GPU adapter and the installed game"]
fn dropped_views_free_gpu_resources() {
    let rs = egui_kittest::wgpu::create_render_state(
        egui_kittest::wgpu::default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    march_studio_map::init(&rs);
    let mut h = Harness::builder()
        .with_size(vec2(640.0, 400.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(ThemeKind::Slate).apply(ctx);
        })
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(
            rs.clone(),
        ))
        .build_ui_state(|ui, v: &mut MapView| v.show(ui), view());
    h.run_steps(2);
    h.render().unwrap();
    assert_eq!(march_studio_map::gpu::resident(&rs), (1, 1, 1));
    // Replacing the view (a closed tab, a reopened picker) frees the old
    // one's textures; the map stays uploaded for the new one.
    for _ in 0..3 {
        *h.state_mut() = view();
        h.run_steps(2);
        h.render().unwrap();
        assert_eq!(march_studio_map::gpu::resident(&rs), (1, 1, 1));
    }
    // No view left: nothing stays on the GPU.
    *h.state_mut() = MapView::new();
    assert_eq!(march_studio_map::gpu::resident(&rs), (0, 0, 0));
}
