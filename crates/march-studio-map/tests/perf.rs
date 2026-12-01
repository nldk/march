//! Performance against the installed game (ignored by default; run with
//! `cargo test --release -p march-studio-map --test perf -- --ignored --nocapture`).

use march_studio_map::{MapMode, MapSpec, Scene};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
#[ignore = "needs the installed game"]
fn mode_switch_under_50ms() {
    let pack = Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
    let spec = MapSpec::from_pack(pack).expect("the game is installed");
    let loaded = spec.load().expect("map loads");
    println!(
        "map + look loaded in {:?} ({:?}), {} provinces",
        loaded.took,
        loaded.status,
        loaded.map.provinces().len()
    );
    let start = Instant::now();
    let scene = Scene::new(loaded.map.clone());
    println!("scene (labels, indexes) built in {:?}", start.elapsed());
    let mut worst = Duration::ZERO;
    for mode in MapMode::ALL {
        let start = Instant::now();
        let t = scene.tables(mode, None);
        let took = start.elapsed();
        println!("{:<18} {took:?} ({}x{})", mode.name(), t.width, t.rows);
        worst = worst.max(took);
    }
    let sel = scene.select(scene.map.state(6).unwrap().provinces[0]);
    let mut t = scene.tables(MapMode::Political, None);
    let start = Instant::now();
    scene.mark_selected(&mut t, &sel);
    println!("selection change {:?}", start.elapsed());
    assert!(
        worst < Duration::from_millis(50),
        "slowest mode switch {worst:?}"
    );
}
