//! Screenshots of the Map tab's States mode (Studio part 5) over the
//! installed game, in both themes, for a person to look at: the
//! "Painting into" card, province borders, the painted new state, a
//! Shift+click selection, the new state's card in the Inspector.
//!
//! `cargo test -p march-studio --test map_states_screens -- --ignored`
//! writes PNGs to `target/studio-screens/map-states/`. Needs a GPU adapter
//! and the installed game.

use egui_kittest::Harness;
use march_studio::Studio;
use march_studio::actions::Action;
use march_studio::jobs::{Toolchain, driver_compiler};
use march_studio::panels::map::MapEdit;
use march_studio::settings::{RecentProjects, Settings, ThemeChoice};
use march_studio::testing::RecordingLauncher;
use march_studio_setup::states::Target;
use march_studio_ui::Selection;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn out_dir() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let dir = target.join("studio-screens/map-states");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn project(dir: &Path) -> PathBuf {
    let root = dir.join("lowlands");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("mod.toml"),
        "[mod]\nname = \"Lowlands\"\nid = \"lowlands\"\nversion = \"0.1.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n",
    )
    .unwrap();
    std::fs::write(root.join("src/main.march"), "").unwrap();
    std::fs::write(root.join("src/map.march"), "// The states.\n").unwrap();
    root
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    let rs = egui_kittest::wgpu::create_render_state(
        egui_kittest::wgpu::default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    march_studio_map::init(&rs);
    Harness::builder()
        .with_size([1600.0, 940.0])
        .with_accessibility_check(false)
        .with_step_dt(1.0 / 60.0)
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs))
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio)
}

fn step_until(h: &mut Harness<'_, Studio>, secs: u64, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(secs), "timed out");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
}

fn shot(h: &mut Harness<'_, Studio>, name: &str) {
    h.run_steps(40);
    let img = h.render().expect("render (needs a GPU adapter)");
    let img = image::imageops::crop_imm(&img, 8, 8, img.width() - 16, img.height() - 16).to_image();
    let path = out_dir().join(format!("{name}.png"));
    img.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

#[test]
#[ignore = "writes screenshots; needs a GPU adapter and the installed game"]
fn map_states_screenshots() {
    for theme in [ThemeChoice::Wartime, ThemeChoice::Slate] {
        let t = theme.label().to_lowercase();
        let tmp = tempfile::tempdir().unwrap();
        let root = project(tmp.path());
        let settings = Settings {
            theme,
            ..Settings::default()
        };
        let toolchain = Toolchain {
            packs: march_studio::packs::registrations(),
            compiler: driver_compiler,
            launcher: Arc::new(RecordingLauncher::default()),
        };
        let mut s = Studio::new(settings, RecentProjects::default(), toolchain);
        s.open_project(&root).unwrap();
        let mut h = harness(s);
        h.run_steps(4);
        step_until(&mut h, 120, |s| {
            let p = s.project().unwrap();
            p.map_panel().map().is_some()
                && p.ws
                    .latest_check()
                    .is_some_and(|c| c.output.is_some() && p.ws.check_is_current())
        });
        // A new state from the north of Flanders (the game's state 6).
        let (kempen, rest) = {
            let p = h.state().project().unwrap();
            let map = p.map_panel().map().unwrap().clone();
            let mut provs = map.state(6).unwrap().provinces.clone();
            provs.sort_unstable();
            let half = provs.len() / 2;
            (provs[..half].to_vec(), provs[half..].to_vec())
        };
        let list = kempen
            .iter()
            .map(|p| format!("Province({p})"))
            .collect::<Vec<_>>()
            .join(", ");
        {
            let ws = &mut h.state_mut().project_mut().unwrap().ws;
            let path = Path::new("src/map.march");
            let doc = ws.document(path).unwrap().text.clone();
            ws.apply(march_edit::EditOp::ReplaceText {
                file: path.into(),
                start: doc.len() as u32,
                end: doc.len() as u32,
                text: format!(
                    "\nstate Kempen {{\n    name = \"Kempen\"\n    provinces = [{list}]\n    \
                     owner = BEL\n    cores += [BEL]\n    category = rural\n    \
                     manpower = 120000\n}}\n"
                ),
            })
            .unwrap();
        }
        h.state_mut()
            .queue(Action::ShowOnMap(Selection::Country("BEL".into())));
        h.run_steps(10);
        {
            let panel = h.state_mut().project_mut().unwrap().map_panel_mut();
            panel.set_edit(MapEdit::States);
        }
        h.run_steps(6);
        {
            let panel = h.state_mut().project_mut().unwrap().map_panel_mut();
            let states = panel.states_mut();
            states.painting = Some(Target::New("Kempen".into()));
            states.selected = rest.iter().take(2).copied().collect();
        }
        let id = h
            .state()
            .project()
            .unwrap()
            .map_panel()
            .setup()
            .world()
            .new_state_id("Kempen")
            .expect("Kempen numbered");
        h.state_mut().project_mut().unwrap().selection = Selection::State(id);
        h.run_steps(60);
        shot(&mut h, &format!("states-paint-{t}"));

        // Naming a new state from the Shift+click selection; Hierarchy's
        // States list open.
        {
            let panel = h.state_mut().project_mut().unwrap().map_panel_mut();
            let states = panel.states_mut();
            states.naming = Some(("Antwerpen".into(), states.selected.clone()));
        }
        h.state_mut().project_mut().unwrap().selection = Selection::State(6);
        h.run_steps(10);
        shot(&mut h, &format!("states-new-{t}"));

        // Created with provinces that can't move (a sea province, a
        // one-province state's only one): the toast says which.
        let (sea, only) = {
            let p = h.state().project().unwrap();
            let map = p.map_panel().map().unwrap().clone();
            let sea = map
                .provinces()
                .iter()
                .find(|q| q.kind() == march_map::ProvinceKind::Sea)
                .map(|q| q.id())
                .expect("a sea province");
            let only = map
                .states()
                .find(|s| s.provinces.len() == 1 && s.owner.as_deref() == Some("HOL"))
                .or_else(|| map.states().find(|s| s.provinces.len() == 1))
                .map(|s| s.provinces[0])
                .expect("a one-province state");
            (sea, only)
        };
        {
            let panel = h.state_mut().project_mut().unwrap().map_panel_mut();
            let states = panel.states_mut();
            let mut provinces: Vec<u32> = rest.iter().take(2).copied().collect();
            provinces.extend([sea, only]);
            states.naming = Some(("Antwerpen".into(), provinces));
        }
        h.run_steps(4);
        use egui_kittest::kittest::Queryable;
        h.get_by_label("Create").click();
        h.run_steps(4);
        shot(&mut h, &format!("states-left-out-{t}"));

        // Only a lake: no new state, and the message says why.
        let lake = {
            let p = h.state().project().unwrap();
            let map = p.map_panel().map().unwrap().clone();
            map.provinces()
                .iter()
                .find(|q| {
                    q.kind() == march_map::ProvinceKind::Lake && map.state_of(q.id()).is_some()
                })
                .map(|q| q.id())
                .expect("a lake in a state")
        };
        {
            let panel = h.state_mut().project_mut().unwrap().map_panel_mut();
            panel.states_mut().naming = Some(("Meer".into(), vec![lake]));
        }
        h.run_steps(4);
        h.get_by_label("Create").click();
        h.run_steps(4);
        shot(&mut h, &format!("states-lake-{t}"));
    }
}
