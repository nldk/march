//! Game knowledge for `march check` (contract 2, `march-check`): which
//! constructs must be fired, which folders define which IDs, where sprites
//! and the error log live. Pure data; a pack loads it from TOML.

use serde::Deserialize;

/// Everything game-specific the checks need. Every list may be empty: the
/// check that needs it then finds nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CheckRules {
    /// W1101: constructs whose instances must be referenced (fired) by
    /// something in the mod.
    pub unreferenced: Vec<UnreferencedRule>,
    /// W1102: constructs with prerequisite / mutual-exclusion clauses.
    pub prerequisites: Vec<PrerequisiteRule>,
    /// W1103/W1104: `{ ref = "Kind" }` parameter kinds that are flags
    /// (set by effects, checked by triggers). Variables are always checked.
    pub flag_kinds: Vec<String>,
    /// W1105: player-visible text fields.
    pub visible_text: Vec<TextRule>,
    /// W1106: fields naming a sprite.
    pub icons: Vec<IconRule>,
    /// Where sprite definitions live (game install, other mods, our output).
    pub sprites: Option<SpriteRule>,
    /// W1130: constructs whose generated IDs save games keep.
    pub saved: Vec<String>,
    /// W1111: how Paradox script files define top-level IDs.
    pub ids: Vec<IdRule>,
    /// W1112: the localisation folder (searched recursively for `.yml`).
    pub loc_dir: Option<String>,
    /// Paths every mod has (never reported as overwritten, W1110).
    pub ignore_files: Vec<String>,
    /// The game's error log, relative to the parent of the user mod folder.
    pub error_log: Option<String>,
    /// `march test`: how tests are declared, run and logged. `None`: the
    /// game has no tests.
    pub tests: Option<TestRules>,
}

/// `march test` (spec §8.1). Debug builds call `runner_hook` once with a
/// synthetic declaration: `generated_id` = the runner ID, field `run` = the
/// run ID (string), `children` = every top-level `construct` declaration in
/// source order. The hook writes code that logs the `MARCH_TEST` protocol
/// (`march_check::TEST_MARKER`) to the game's log.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestRules {
    /// Construct of test declarations.
    pub construct: String,
    /// Child construct of one check, numbered from 1 in source order.
    pub expect: String,
    /// Lowering hook that writes the runner.
    pub runner_hook: String,
    /// The runner's generated ID; `{mod_id}` is replaced.
    pub runner_id: String,
    /// What the user types in game to run the tests; `{mod_id}` and
    /// `{runner_id}` are replaced.
    pub command: String,
    /// The log the results go to, relative to the parent of the user mod
    /// folder.
    pub log: String,
}

impl TestRules {
    pub fn runner_id(&self, mod_id: &str) -> String {
        self.runner_id.replace("{mod_id}", mod_id)
    }

    pub fn command(&self, mod_id: &str) -> String {
        self.command
            .replace("{runner_id}", &self.runner_id(mod_id))
            .replace("{mod_id}", mod_id)
    }
}

/// A test on a declaration's field. An absent field passes no test.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldTest {
    pub field: String,
    pub is: FieldIs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldIs {
    True,
    False,
    NonZero,
    NonEmpty,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnreferencedRule {
    pub construct: String,
    /// Exempt when any test passes (the game fires it on its own).
    #[serde(default)]
    pub unless: Vec<FieldTest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrerequisiteRule {
    pub construct: String,
    /// `refs` clause listing prerequisites.
    pub requires: String,
    /// `refs` clause listing mutually exclusive instances (symmetric).
    #[serde(default)]
    pub excludes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextRule {
    pub construct: String,
    pub field: String,
    /// Localisation key that may hold the text instead; `{id}` is the
    /// generated ID.
    pub loc_key: String,
    #[serde(default)]
    pub unless: Vec<FieldTest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconRule {
    pub construct: String,
    pub field: String,
    /// Value used when the field is absent.
    #[serde(default)]
    pub default: Option<String>,
    /// Added to the value unless it already starts with it.
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub unless: Vec<FieldTest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteRule {
    /// Folders (relative to a game or mod root) holding sprite files.
    pub dirs: Vec<String>,
    /// File extension without the dot.
    pub extension: String,
    /// Top-level block whose child blocks define sprites by `name`.
    pub container: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdRule {
    /// Shown in messages: `event`, `focus`, `scripted effect`.
    pub kind: String,
    /// Folder (relative to a mod root) whose files are read, not recursive.
    pub dir: String,
    /// Keys of nested blocks leading to a definition: `*` matches any key,
    /// `a|b` either. Only block values are followed.
    pub path: Vec<String>,
    /// The ID is this field's value; `None` → the last block's key.
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default = "txt")]
    pub extension: String,
}

fn txt() -> String {
    "txt".to_owned()
}

impl CheckRules {
    pub fn from_toml(text: &str) -> Result<CheckRules, toml::de::Error> {
        toml::from_str(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_parse_from_toml() {
        let rules = CheckRules::from_toml(
            r#"
            flag_kinds = ["Flag"]
            saved = ["event"]
            loc_dir = "localisation"
            ignore_files = ["descriptor.mod"]
            error_log = "logs/error.log"
            sprites = { dirs = ["interface"], extension = "gfx", container = "spriteTypes" }

            [[unreferenced]]
            construct = "event"
            unless = [{ field = "triggeredOnly", is = "false" }, { field = "mtth", is = "nonzero" }]

            [[prerequisites]]
            construct = "focus"
            requires = "requires"
            excludes = "excludes"

            [[visible_text]]
            construct = "event"
            field = "title"
            loc_key = "{id}.title"
            unless = [{ field = "hidden", is = "true" }]

            [[icons]]
            construct = "focus"
            field = "icon"
            default = "goal_unknown"
            prefix = "GFX_"

            [[ids]]
            kind = "event"
            dir = "events"
            path = ["a_event|b_event"]
            field = "id"
            "#,
        )
        .unwrap();
        assert_eq!(rules.flag_kinds, ["Flag"]);
        assert_eq!(rules.unreferenced[0].unless[1].is, FieldIs::NonZero);
        assert_eq!(rules.prerequisites[0].excludes.as_deref(), Some("excludes"));
        assert_eq!(rules.visible_text[0].loc_key, "{id}.title");
        assert_eq!(rules.icons[0].prefix, "GFX_");
        assert_eq!(rules.ids[0].extension, "txt");
        assert_eq!(rules.sprites.unwrap().container, "spriteTypes");
        assert!(CheckRules::from_toml("nope = 1").is_err());
        assert!(rules.tests.is_none());
    }

    #[test]
    fn test_rules_parse_from_toml() {
        let rules = CheckRules::from_toml(
            r#"
            [tests]
            construct = "test"
            expect = "expect"
            runner_hook = "testRunner"
            runner_id = "{mod_id}_tests.1"
            command = "event {runner_id}"
            log = "logs/game.log"
            "#,
        )
        .unwrap();
        let tests = rules.tests.unwrap();
        assert_eq!(tests.runner_id("m"), "m_tests.1");
        assert_eq!(tests.command("m"), "event m_tests.1");
        assert_eq!(tests.log, "logs/game.log");
    }
}
