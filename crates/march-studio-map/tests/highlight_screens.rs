//! Screenshots of a filter-preview highlight on the installed game's map,
//! evaluated like the build does (`march_sema::filter`), written to
//! `target/studio-screens/`. Need a GPU adapter and the installed game:
//! `cargo test -p march-studio-map --test highlight_screens -- --ignored --nocapture`.

use egui::vec2;
use egui_kittest::Harness;
use march_gamepack::GamePack;
use march_studio_map::{MapMode, MapSpec, MapView};
use march_studio_ui::{Highlight, Picked, Theme, ThemeKind};
use std::path::PathBuf;
use std::sync::Arc;

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
#[ignore = "needs a GPU adapter and the installed game; writes target/studio-screens"]
fn filter_highlight_screens() {
    let pack = Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
    let install = pack.detect_install().expect("game install");
    let game = pack.load_game(Some(&install)).unwrap();
    let cond = "s.continent == europe && s.coastal && s.manpower > 500000";
    let ids = march_sema::filter::GameQuery::new(&game, pack.as_ref())
        .filter("states", "s", cond)
        .unwrap();
    println!("{cond}: {} states", ids.len());
    let mut h = Highlight::new(Picked::States(
        ids.iter().filter_map(|i| i.parse().ok()).collect(),
    ));
    h.note = Some(format!("where ({cond})"));
    let loaded = MapSpec::from_pack(pack.clone()).unwrap().load().unwrap();
    for (theme, tag) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        for (look, suffix) in [(false, ""), (true, "_game")] {
            let rs = egui_kittest::wgpu::create_render_state(
                egui_kittest::wgpu::default_wgpu_setup(),
                egui_wgpu::RendererOptions::PREDICTABLE,
            );
            march_studio_map::init(&rs);
            let mut view = MapView::with_loaded(march_studio_map::Loaded {
                map: loaded.map.clone(),
                look: loaded.look.clone(),
                status: loaded.status,
                took: loaded.took,
            });
            view.set_mode(MapMode::Political);
            view.game_look = look;
            view.set_highlight(Some(h.clone()));
            view.fit_highlight();
            let mut harness = Harness::builder()
                .with_size(vec2(1280.0, 760.0))
                .with_pixels_per_point(1.5)
                .with_theme(egui::Theme::Dark)
                .with_context_setup(move |ctx| {
                    march_studio_ui::install_fonts(ctx);
                    Theme::get(theme).apply(ctx);
                })
                .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs))
                .build_ui_state(|ui, v: &mut MapView| v.show(ui), view);
            harness.run_steps(90);
            let img = harness.render().expect("render (needs a GPU adapter)");
            let path = out_dir().join(format!("map_filter_highlight{suffix}_{tag}.png"));
            img.save(&path).unwrap();
            println!("wrote {}", path.display());
        }
    }
}
