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
    game_version: "1.20.*",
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

/// Reload commands from the 1.20 console documentation
/// (`documentation/console_commands_documentation.md`): `reload_textures`
/// (alias `rt`), `reloadinterface`, `reloadtechnologies`, `reloadoob`. It
/// lists no command to reload localisation or other script files.
const RELOADS: &[(&str, &str)] = &[
    ("gfx/", "reload_textures"),
    ("interface/", "reloadinterface"),
    ("common/technologies/", "reloadtechnologies"),
    ("history/units/", "reloadoob <TAG>"),
];

fn hoi4_reload_hint(changed: &[String]) -> Vec<String> {
    let mut commands = Vec::new();
    let mut others = 0;
    for c in changed {
        match RELOADS.iter().find(|(prefix, _)| c.starts_with(prefix)) {
            Some((_, cmd)) if !commands.contains(cmd) => commands.push(*cmd),
            Some(_) => {}
            None => others += 1,
        }
    }
    let mut lines = Vec::new();
    if !commands.is_empty() {
        lines.push("In the game console (`~`), reload what changed:".to_owned());
        lines.extend(commands.iter().map(|c| format!("  {c}")));
    }
    if others > 0 {
        let files = if others == 1 { "file" } else { "files" };
        lines.push(format!(
            "{others} changed {files} (events, focuses, localisation, …) have no reload \
             command in the game console; restart the game to load them."
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::hoi4_reload_hint;

    fn hint(changed: &[&str]) -> Vec<String> {
        let changed: Vec<String> = changed.iter().map(|s| s.to_string()).collect();
        hoi4_reload_hint(&changed)
    }

    #[test]
    fn nothing_changed_needs_nothing() {
        assert!(hint(&[]).is_empty());
    }

    #[test]
    fn documented_console_commands_per_folder() {
        let lines = hint(&[
            "gfx/interface/goals/m/m__a.dds",
            "gfx/flags/BEL.tga",
            "interface/m_goals.gfx",
            "common/technologies/m.txt",
            "history/units/BEL_1936.txt",
        ]);
        let text = lines.join("\n");
        assert!(lines[0].contains("console"), "{text}");
        for cmd in [
            "  reload_textures",
            "  reloadinterface",
            "  reloadtechnologies",
            "  reloadoob <TAG>",
        ] {
            assert_eq!(
                lines.iter().filter(|l| l.starts_with(cmd)).count(),
                1,
                "{text}"
            );
        }
        assert!(!text.contains("restart"), "{text}");
        assert!(!text.contains("reloadloc"), "{text}");
    }

    #[test]
    fn other_changes_need_a_restart() {
        let lines = hint(&[
            "events/m_events.txt",
            "localisation/english/m_l_english.yml",
        ]);
        let text = lines.join("\n");
        assert_eq!(lines.len(), 1, "{text}");
        assert!(text.contains("restart"), "{text}");
        assert!(text.contains("2 changed files"), "{text}");
        assert!(
            !lines.iter().any(|l| l.trim_start().starts_with("reload")),
            "no undocumented `reload <file>`: {text}"
        );
    }
}
