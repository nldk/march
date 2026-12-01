//! The one place in the Studio that names game packs (allow-listed in
//! `crates/march-cli/tests/core_is_game_agnostic.rs`). Adding a game = one
//! more registration and one more `StudioPackInfo`.

use crate::icons;
use march_build::session::{PackRegistration, locate_pack_dir};
use march_gamepack::GamePack;
use march_hoi4::{Hoi4Pack, templates};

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
    /// Hierarchy groups shown first, in this order.
    pub groups: &'static [GroupInfo],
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
        groups: &[],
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

static INFO: &[StudioPackInfo] = &[StudioPackInfo {
    id: "hoi4",
    game_name: "Hearts of Iron IV",
    focus_tree_keyword: "focusTree",
    event_keyword: "event",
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
    let pack = match locate_pack_dir("hoi4") {
        Some(dir) => Hoi4Pack::from_dir(&dir),
        None => Hoi4Pack::bundled(),
    };
    pack.map(|p| Box::new(p) as Box<dyn GamePack>)
        .map_err(|e| e.to_string())
}
