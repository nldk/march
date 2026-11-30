//! The game packs compiled into `march` (spec §7.2). This is the only file of
//! the CLI that names a specific game; `tests/core_is_game_agnostic.rs`
//! allow-lists it. Adding a game = one more entry here.

use march_build::session::{PackRegistration, locate_pack_dir};
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;

pub fn packs() -> &'static [PackRegistration] {
    PACKS
}

static PACKS: &[PackRegistration] = &[PackRegistration {
    id: "hoi4",
    load: load_hoi4,
    game_version: "1.16.*",
    main_template: HOI4_MAIN,
    reload_hint: hoi4_reload_hint,
}];

fn load_hoi4() -> Result<Box<dyn GamePack>, String> {
    let pack = match locate_pack_dir("hoi4") {
        Some(dir) => Hoi4Pack::from_dir(&dir),
        None => Hoi4Pack::bundled(),
    };
    pack.map(|p| Box::new(p) as Box<dyn GamePack>)
        .map_err(|e| e.to_string())
}

const HOI4_MAIN: &str = r#"// Your mod's first event. `march build` compiles the mod into target/,
// `march install` copies it into the game's mod folder.
event Welcome for Country {
    title = "Welcome"
    desc  = "This event was written in MARCH."

    option "Thanks" {
        politicalPower += 10
    }
}
"#;

// TODO(track D): verify against the game; this is a first approximation.
fn hoi4_reload_hint(changed: &[String]) -> Vec<String> {
    if changed.is_empty() {
        return Vec::new();
    }
    let mut lines = vec!["In the game console (`~`), reload what changed:".to_owned()];
    if changed.iter().any(|c| c.starts_with("localisation/")) {
        lines.push("  reloadloc".to_owned());
    }
    if changed
        .iter()
        .any(|c| c.starts_with("interface/") || c.starts_with("gfx/"))
    {
        lines.push("  reloadinterface".to_owned());
    }
    for c in changed {
        let script = !["localisation/", "interface/", "gfx/"]
            .iter()
            .any(|p| c.starts_with(p))
            && c.ends_with(".txt");
        if script {
            let name = c.rsplit('/').next().unwrap_or(c);
            lines.push(format!("  reload {name}"));
        }
    }
    lines.push("New focus trees or changed descriptors need a game restart.".to_owned());
    lines
}
