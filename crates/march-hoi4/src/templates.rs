//! What a new HOI4 project starts with (`march new`, the Studio's New
//! project): shared by every front end that registers this pack.

/// `game_version` written when the installed game's version is unknown.
pub const DEFAULT_GAME_VERSION: &str = "1.20.*";

/// `src/main.march` of a new project.
pub const NEW_PROJECT_MAIN: &str = r#"// Your mod's first event. `march build` compiles the mod into target/,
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
