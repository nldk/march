//! The installed game, through the `march` binary: `march pack sync`, the
//! generated data note, the game version warning and `march new`'s version.
//! The game install is a hand-written fixture, never a copy of game files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const EFFECTS: &str = "# Effects

## do_thing

* Supported Scopes: COUNTRY
* Supported Targets: none

```
Does a thing.
```
";

const TRIGGERS: &str = "# Triggers

## has_thing

* Supported Scopes: COUNTRY
* Supported Targets: none
";

struct Env {
    tmp: tempfile::TempDir,
}

impl Env {
    fn new() -> Env {
        Env {
            tmp: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.tmp.path()
    }

    fn cache(&self) -> PathBuf {
        self.path().join(".cache")
    }

    /// A fake game install with `rawVersion` = `version`.
    fn install(&self, version: &str) -> PathBuf {
        let dir = self.path().join(format!("game-{version}"));
        let write = |rel: &str, text: &str| {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        write(
            "launcher-settings.json",
            &format!(r#"{{ "rawVersion": "{version}" }}"#),
        );
        write("documentation/effects_documentation.md", EFFECTS);
        write("documentation/triggers_documentation.md", TRIGGERS);
        dir
    }

    fn march(&self, cwd: &Path, args: &[&str], game_dir: Option<&Path>) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_march"));
        cmd.current_dir(cwd)
            .args(args)
            .env("NO_COLOR", "1")
            .env("MARCH_CACHE_DIR", self.cache())
            .env_remove("MARCH_GAME_DIR");
        if let Some(dir) = game_dir {
            cmd.env("MARCH_GAME_DIR", dir);
        }
        cmd.output().expect("run march")
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn game_version(project: &Path) -> String {
    let m = march_project::Manifest::parse(&fs::read_to_string(project.join("mod.toml")).unwrap())
        .unwrap();
    m.r#mod.game_version
}

#[test]
fn new_uses_the_installed_game_version() {
    let env = Env::new();
    let install = env.install("1.20.0.0");
    let out = env.march(
        env.path(),
        &["new", "a", "--game-dir", install.to_str().unwrap()],
        None,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(game_version(&env.path().join("a")), "1.20.*");

    let older = env.install("1.16.9");
    let out = env.march(env.path(), &["new", "b"], Some(&older));
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        game_version(&env.path().join("b")),
        "1.16.*",
        "MARCH_GAME_DIR"
    );
}

#[test]
fn pack_sync_writes_generated_data_and_builds_pick_it_up() {
    let env = Env::new();
    let install = env.install("1.20.0.0");
    assert!(
        env.march(env.path(), &["new", "m"], Some(&install))
            .status
            .success()
    );
    let project = env.path().join("m");

    let before = env.march(&project, &["check"], Some(&install));
    let err = stderr(&before);
    assert!(
        err.contains("note: ") && err.contains("march pack sync"),
        "{err}"
    );
    assert!(!err.contains("W0902"), "{err}");

    let sync = env.march(
        &project,
        &["pack", "sync", "--game-dir", install.to_str().unwrap()],
        None,
    );
    assert!(sync.status.success(), "{}", stderr(&sync));
    let generated = env.cache().join("packs/hoi4/1.20.0.0/generated.toml");
    assert!(generated.is_file());
    let text = fs::read_to_string(&generated).unwrap();
    assert!(
        text.contains("do_thing") && text.contains("has_thing"),
        "{text}"
    );
    assert!(stdout(&sync).contains("1.20.0.0"), "{}", stdout(&sync));

    let after = env.march(&project, &["check"], Some(&install));
    assert!(
        !stderr(&after).contains("march pack sync"),
        "{}",
        stderr(&after)
    );
}

#[test]
fn pack_sync_outside_a_project_uses_the_default_pack() {
    let env = Env::new();
    let install = env.install("1.20.0.0");
    let out = env.march(env.path(), &["pack", "sync"], Some(&install));
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        env.cache()
            .join("packs/hoi4/1.20.0.0/generated.toml")
            .is_file()
    );
}

#[test]
fn pack_sync_with_a_folder_that_is_no_game_fails() {
    let env = Env::new();
    let empty = env.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let out = env.march(
        env.path(),
        &["pack", "sync", "--game-dir", empty.to_str().unwrap()],
        None,
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("error:"), "{}", stderr(&out));
}

#[test]
fn installed_version_outside_game_version_warns() {
    let env = Env::new();
    let old = env.install("1.16.9");
    assert!(
        env.march(env.path(), &["new", "m"], Some(&old))
            .status
            .success()
    );
    let newer = env.install("1.20.0.0");
    let out = env.march(&env.path().join("m"), &["check"], Some(&newer));
    let err = stderr(&out);
    assert!(err.contains("warning[W0902]"), "{err}");
    assert!(err.contains("1.20.0.0") && err.contains("1.16.*"), "{err}");
}
