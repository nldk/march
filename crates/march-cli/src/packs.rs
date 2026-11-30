//! The game packs compiled into `march` (spec §7.2). This is the only file of
//! the CLI that names a specific game; `tests/core_is_game_agnostic.rs`
//! allow-lists it. Adding a game = one more entry here.

use crate::embedded;
use march_build::session::{PackRegistration, locate_pack_dir};
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use std::path::PathBuf;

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
    load_hoi4_from(locate_pack_dir("hoi4"), || embedded::extract("hoi4"))
}

/// The pack from `found` (`$MARCH_PACKS_DIR`, next to the binary), else
/// from the copy embedded in the binary (extracted by `embedded`), else
/// from this source tree.
fn load_hoi4_from(
    found: Option<PathBuf>,
    embedded: impl FnOnce() -> Option<PathBuf>,
) -> Result<Box<dyn GamePack>, String> {
    let pack = match found.or_else(embedded) {
        Some(dir) => Hoi4Pack::from_dir(&dir),
        None => Hoi4Pack::bundled(),
    };
    pack.map(|p| Box::new(p) as Box<dyn GamePack>)
        .map_err(|e| e.to_string())
}

const HOI4_MAIN: &str = r#"// Your mod's first event. `march build` compiles the mod into target/,
// `march install` copies it into the game's mod folder. Nothing fires this
// event yet: try it in the game console with `event <your mod id>.1`.
@allow(neverFired)
event Welcome for Country {
    title = "Welcome"
    desc = "This event was written in MARCH."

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
        let (files, have, them) = if others == 1 {
            ("file", "has", "it")
        } else {
            ("files", "have", "them")
        };
        lines.push(format!(
            "{others} changed {files} (events, focuses, localisation, …) {have} no reload \
             command in the game console; restart the game to load {them}."
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::hoi4_reload_hint;
    use march_gamepack::GamePack;
    use march_hoi4::Hoi4Pack;

    /// The copy compiled into the binary is the same pack as the source tree.
    #[test]
    fn embedded_pack_matches_bundled() {
        let base = tempfile::tempdir().unwrap();
        let dir = crate::embedded::extract_to("hoi4", base.path()).unwrap();
        let embedded = Hoi4Pack::from_dir(&dir).unwrap();
        let bundled = Hoi4Pack::bundled().unwrap();
        assert!(!bundled.data().effects.is_empty());
        assert_eq!(embedded.data(), bundled.data());
        assert_eq!(embedded.manifest(), bundled.manifest());
        assert_eq!(embedded.check_rules(), bundled.check_rules());
        let lib = |dir: &std::path::Path| {
            let mut files: Vec<(String, String)> = std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .map(|p| {
                    let name = p.file_name().unwrap().to_string_lossy().into_owned();
                    (name, std::fs::read_to_string(&p).unwrap())
                })
                .collect();
            files.sort();
            files
        };
        assert_eq!(lib(embedded.lib_dir()), lib(bundled.lib_dir()));
    }

    /// Without `$MARCH_PACKS_DIR` or a `packs/` folder next to the test
    /// binary, `march` loads the embedded copy, not the source tree.
    #[test]
    fn load_falls_back_to_the_embedded_copy() {
        let base = tempfile::tempdir().unwrap();
        let embedded = || crate::embedded::extract_to("hoi4", base.path()).ok();
        let pack = super::load_hoi4_from(None, embedded).unwrap();
        assert!(
            pack.lib_dir()
                .starts_with(base.path().join("bundled-packs")),
            "{}",
            pack.lib_dir().display()
        );
        let found = tempfile::tempdir().unwrap();
        let dir = crate::embedded::extract_to("hoi4", found.path()).unwrap();
        let pack = super::load_hoi4_from(Some(dir.clone()), || unreachable!()).unwrap();
        assert_eq!(pack.lib_dir(), dir.join("lib"));
    }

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
        assert!(
            text.contains("2 changed files (events, focuses, localisation, …) have"),
            "{text}"
        );
        let one = hint(&["events/m_events.txt"]).join("\n");
        assert!(
            one.contains("1 changed file (events, focuses, localisation, …) has"),
            "{one}"
        );
        assert!(
            !lines.iter().any(|l| l.trim_start().starts_with("reload")),
            "no undocumented `reload <file>`: {text}"
        );
    }
}
