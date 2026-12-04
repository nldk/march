//! The one place in the Studio that names game packs (allow-listed in
//! `crates/march-cli/tests/core_is_game_agnostic.rs`). Adding a game = one
//! more registration and one more `StudioPackInfo`.

use crate::icons;
use march_build::session::{PackRegistration, locate_pack_dir};
use march_embedded_packs as embedded;
use march_gamepack::GamePack;
use march_hoi4::{Hoi4Pack, templates};
use std::path::PathBuf;

/// What the Studio shows per game, beyond what the pack itself knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StudioPackInfo {
    /// Matches `PackRegistration::id`.
    pub id: &'static str,
    /// The game's name in UI text ("Start <name>").
    pub game_name: &'static str,
    /// Construct keyword opened in the focus tree editor.
    pub focus_tree_keyword: &'static str,
    /// Construct keyword opened in the event editor.
    pub event_keyword: &'static str,
    /// Construct keywords opened in the decision category editor (a mod's
    /// category, decisions added to a game category).
    pub decision_category_keywords: &'static [&'static str],
    /// Construct keyword opened in the spirit editor.
    pub spirit_keyword: &'static str,
    /// Construct keyword opened in the character editor.
    pub character_keyword: &'static str,
    /// Construct keyword opened in the country setup editor (a country's
    /// starting position); empty for a game without one.
    pub setup_keyword: &'static str,
    /// The state-wide building that is a state's infrastructure: the Map
    /// tab's Supply mode shows it, and a new state made from provinces
    /// copies it from the state that gave most of them. Empty: none.
    pub infrastructure_building: &'static str,
    /// Hierarchy groups shown first, in this order.
    pub groups: &'static [GroupInfo],
    /// Children the Hierarchy offers "+ New …" for under their parent.
    pub children: &'static [ChildInfo],
}

/// A kind of nested declaration added from the Hierarchy ("+ New
/// decision" under a decision category).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildInfo {
    /// Keyword of the parent declaration.
    pub parent: &'static str,
    pub keyword: &'static str,
    /// Singular, for "New <noun>".
    pub noun: &'static str,
    /// Text of the new declaration; `{name}` is replaced.
    pub template: &'static str,
}

/// A Hierarchy group for one construct keyword.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupInfo {
    pub keyword: &'static str,
    /// Plural label ("Events").
    pub label: &'static str,
    /// Singular, for "New <noun>…".
    pub noun: &'static str,
    pub icon: &'static str,
    /// Text of a new declaration; `{name}` is replaced.
    pub template: &'static str,
}

impl StudioPackInfo {
    /// For a game this Studio build has no display data for.
    pub const GENERIC: StudioPackInfo = StudioPackInfo {
        id: "",
        game_name: "the game",
        focus_tree_keyword: "",
        event_keyword: "",
        decision_category_keywords: &[],
        spirit_keyword: "",
        character_keyword: "",
        setup_keyword: "",
        infrastructure_building: "",
        groups: &[],
        children: &[],
    };
}

static PACKS: &[PackRegistration] = &[PackRegistration {
    id: "hoi4",
    load: load_hoi4,
    game_version: templates::DEFAULT_GAME_VERSION,
    main_template: templates::NEW_PROJECT_MAIN,
    reload_hint: |_| Vec::new(),
}];

const NEW_FOCUS_TREE: &str = "focusTree {name} for Country {
    focus Start {
        name = \"Start\"
        time = 70 days
    }
}";

const NEW_EVENT: &str = "event {name} for Country {
    title = \"{name}\"
    desc = \"\"

    option \"OK\" {
    }
}";

const NEW_SPIRIT: &str = "spirit {name} {
    name = \"{name}\"
    modifiers {
        stability = 5%
    }
}";

const NEW_DECISION_CATEGORY: &str = "decisionCategory {name} {
    name = \"{name}\"

    decision {name}Decision {
        name = \"{name}\"
        cost = 50
        complete {
            stability += 5%
        }
    }
}";

/// `{name}` is the game category's id (`political_actions`).
const NEW_EXTEND_CATEGORY: &str = "extendCategory {name} {
    decision {name}Decision {
        name = \"New decision\"
        cost = 25
    }
}";

const NEW_DECISION: &str = "decision {name} {
    name = \"{name}\"
    cost = 25
}";

const NEW_CHARACTER: &str = "character {name} {
    name = \"{name}\"
    advisor {
        slot = politicalAdvisor
    }
}";

static INFO: &[StudioPackInfo] = &[StudioPackInfo {
    id: "hoi4",
    game_name: "Hearts of Iron IV",
    focus_tree_keyword: "focusTree",
    event_keyword: "event",
    decision_category_keywords: &["decisionCategory", "extendCategory"],
    children: &[
        ChildInfo {
            parent: "decisionCategory",
            keyword: "decision",
            noun: "decision",
            template: NEW_DECISION,
        },
        ChildInfo {
            parent: "extendCategory",
            keyword: "decision",
            noun: "decision",
            template: NEW_DECISION,
        },
    ],
    spirit_keyword: "spirit",
    character_keyword: "character",
    setup_keyword: "setup",
    infrastructure_building: "infrastructure",
    groups: &[
        GroupInfo {
            keyword: "focusTree",
            label: "Focus trees",
            noun: "focus tree",
            icon: icons::TREE_STRUCTURE,
            template: NEW_FOCUS_TREE,
        },
        GroupInfo {
            keyword: "event",
            label: "Events",
            noun: "event",
            icon: icons::NEWSPAPER,
            template: NEW_EVENT,
        },
        GroupInfo {
            keyword: "spirit",
            label: "National spirits",
            noun: "national spirit",
            icon: icons::FLAG_BANNER,
            template: NEW_SPIRIT,
        },
        GroupInfo {
            keyword: "decisionCategory",
            label: "Decisions",
            noun: "decision category",
            icon: icons::STAMP,
            template: NEW_DECISION_CATEGORY,
        },
        GroupInfo {
            keyword: "extendCategory",
            label: "Decisions in game categories",
            noun: "game category to add to",
            icon: icons::GAVEL,
            template: NEW_EXTEND_CATEGORY,
        },
        GroupInfo {
            keyword: "character",
            label: "Characters",
            noun: "character",
            icon: icons::USER,
            template: NEW_CHARACTER,
        },
    ],
}];

/// Game packs compiled into the Studio.
pub fn registrations() -> &'static [PackRegistration] {
    PACKS
}

/// Studio display data for `game` (a `mod.game`); generic when unknown.
pub fn studio_info(game: &str) -> &'static StudioPackInfo {
    INFO.iter()
        .find(|i| i.id == game)
        .unwrap_or(&StudioPackInfo::GENERIC)
}

fn load_hoi4() -> Result<Box<dyn GamePack>, String> {
    load_hoi4_from(locate_pack_dir("hoi4"), || embedded::extract("hoi4"))
}

/// The pack from `found` (`$MARCH_PACKS_DIR`, next to the binary), else
/// from the copy embedded in the binary (extracted by `embedded`), else
/// from this source tree — the same order as `march`.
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

#[cfg(test)]
mod tests {
    use march_driver::GameSource;
    use march_edit::{EditOp, Workspace};
    use march_embedded_packs as embedded;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Every "New …" template of the Hierarchy is a declaration
    /// `march build` accepts (checked without a game install).
    #[test]
    fn new_declaration_templates_check_clean() {
        let info = super::studio_info("hoi4");
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("mod.toml"),
            "[mod]\nname = \"T\"\nid = \"t\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/main.march"), "").unwrap();
        let pack = Arc::from((super::registrations()[0].load)().unwrap());
        let mut ws = Workspace::open(dir.path(), pack).unwrap();
        ws.set_game_source(GameSource::Install(None));
        assert!(info.groups.len() >= 5);
        for g in info.groups {
            ws.apply(EditOp::AddDecl {
                file: "src/main.march".into(),
                parent: None,
                text: g
                    .template
                    .replace("{name}", &format!("New{}", g.noun.replace(' ', ""))),
            })
            .unwrap_or_else(|e| panic!("{}: {e}", g.keyword));
        }
        ws.request_check();
        let start = Instant::now();
        let snap = loop {
            if let Some(s) = ws.latest_check() {
                break s;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "no check");
            std::thread::sleep(Duration::from_millis(20));
        };
        let errors: Vec<_> = snap
            .diagnostics
            .iter()
            .filter(|(_, d)| d.severity == march_diagnostics::Severity::Error)
            .map(|(_, d)| format!("{} {}", d.code, d.message))
            .collect();
        assert!(
            errors.is_empty(),
            "{errors:#?}\n{}",
            ws.document("src/main.march".as_ref()).unwrap().text
        );
        let keywords: Vec<String> = ws.decls().into_iter().map(|d| d.keyword).collect();
        for g in info.groups {
            assert!(keywords.iter().any(|k| k == g.keyword), "{}", g.keyword);
        }
    }

    /// An installed Studio (no `$MARCH_PACKS_DIR`, no `packs/` next to it)
    /// loads the copy embedded in the binary, not the source tree.
    #[test]
    fn load_falls_back_to_the_embedded_copy() {
        let base = tempfile::tempdir().unwrap();
        let pack =
            super::load_hoi4_from(None, || embedded::extract_to("hoi4", base.path()).ok()).unwrap();
        assert!(
            pack.lib_dir()
                .starts_with(base.path().join("bundled-packs")),
            "{}",
            pack.lib_dir().display()
        );
        assert!(!pack.data().effects.is_empty());
    }
}
