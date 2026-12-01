//! Git libraries against a local temp repository. Skipped when `git` is not
//! on PATH.
mod common;

use common::*;
use march_build::BuildError;
use march_build::project::{LoadOptions, Project};
use march_project::lock::Lockfile;
use std::path::Path;
use std::process::Command;

fn git_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Commits `march-lib.toml` with `version` and tags it `v<version>`.
fn release(repo: &Path, version: &str) -> String {
    write(
        repo,
        "march-lib.toml",
        &format!("[library]\nversion = \"{version}\"\n"),
    );
    write(repo, "src/lib.march", &format!("// {version}\n"));
    git(repo, &["add", "."]);
    git(repo, &["commit", "-q", "-m", version]);
    git(repo, &["tag", "-a", &format!("v{version}"), "-m", version]);
    git(repo, &["rev-parse", "HEAD"])
}

struct Fixture {
    _tmp: tempfile::TempDir,
    repo: std::path::PathBuf,
    root: std::path::PathBuf,
    cache: std::path::PathBuf,
    commits: Vec<String>,
}

fn fixture() -> Option<Fixture> {
    if !git_available() {
        eprintln!("git not on PATH; skipping");
        return None;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("focus repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    let commits = ["1.0.0", "1.2.0", "2.0.0"]
        .iter()
        .map(|v| release(&repo, v))
        .collect();
    Some(Fixture {
        root: tmp.path().join("m"),
        cache: tmp.path().join("cache"),
        repo,
        commits,
        _tmp: tmp,
    })
}

impl Fixture {
    fn url(&self) -> String {
        self.repo.to_string_lossy().replace('\\', "/")
    }
    fn project(&self, libs: &str) -> Result<Project, BuildError> {
        write(
            &self.root,
            "mod.toml",
            &format!("{MOD_TOML}\n[libraries]\n{libs}"),
        );
        Project::load(
            &self.root,
            &LoadOptions {
                cache_dir: Some(self.cache.clone()),
                offline: false,
            },
        )
        .map(|(p, _)| p)
    }
    fn dep(&self, name: &str, extra: &str) -> String {
        format!("{name} = {{ git = \"{}\", {extra} }}\n", self.url())
    }
    fn save_lock(&self, p: &Project) {
        write(&self.root, "march.lock", &p.lock.to_toml());
    }
}

fn versions(p: &Project) -> Vec<String> {
    p.libraries
        .iter()
        .map(|l| format!("{}@{}", l.name, l.version))
        .collect()
}

#[test]
fn version_requirement_picks_highest_matching_tag() {
    let Some(f) = fixture() else { return };
    let p = f.project(&f.dep("focus", "version = \"1\"")).unwrap();
    assert_eq!(versions(&p), ["focus@1.2.0"]);
    assert_eq!(
        p.libraries[0].source,
        format!("git+{}#{}", f.url(), f.commits[1])
    );
    assert!(p.libraries[0].root.join("src/lib.march").is_file());
    assert!(p.libraries[0].root.starts_with(&f.cache));
    let lib_text = &p
        .sources
        .march_files()
        .find(|s| s.display.starts_with("focus@1.2.0/"))
        .unwrap()
        .text;
    assert_eq!(lib_text, "// 1.2.0\n");
}

#[test]
fn transitive_requirements_unify_within_a_major() {
    let Some(f) = fixture() else { return };
    let helper = f.root.parent().unwrap().join("helper");
    write(
        &helper,
        "march-lib.toml",
        &format!(
            "[library]\nversion = \"0.1.0\"\n[libraries]\n{}",
            f.dep("focus", "version = \"1.2\"")
        ),
    );
    let libs = format!(
        "{}helper = {{ path = \"../helper\" }}\n",
        f.dep("focus", "version = \"1.0\"")
    );
    let p = f.project(&libs).unwrap();
    assert_eq!(versions(&p), ["focus@1.2.0", "helper@0.1.0"]);
}

#[test]
fn different_majors_coexist() {
    let Some(f) = fixture() else { return };
    let helper = f.root.parent().unwrap().join("helper");
    write(
        &helper,
        "march-lib.toml",
        &format!(
            "[library]\nversion = \"0.1.0\"\n[libraries]\n{}",
            f.dep("focus", "version = \"2\"")
        ),
    );
    let libs = format!(
        "{}helper = {{ path = \"../helper\" }}\n",
        f.dep("focus", "version = \"1\"")
    );
    let p = f.project(&libs).unwrap();
    assert_eq!(versions(&p), ["focus@1.2.0", "focus@2.0.0", "helper@0.1.0"]);
    assert_eq!(p.lock.libraries.len(), 3);
}

#[test]
fn conflicting_requirements_are_e0905() {
    let Some(f) = fixture() else { return };
    let helper = f.root.parent().unwrap().join("helper");
    write(
        &helper,
        "march-lib.toml",
        &format!(
            "[library]\nversion = \"0.1.0\"\n[libraries]\n{}",
            f.dep("focus", "version = \"1.2\"")
        ),
    );
    let libs = format!(
        "{}helper = {{ path = \"../helper\" }}\n",
        f.dep("focus", "version = \"=1.0.0\"")
    );
    let Err(BuildError::Diagnostics { diagnostics, .. }) = f.project(&libs) else {
        panic!("expected a conflict")
    };
    assert_eq!(diagnostics[0].code, "E0905");
    assert!(diagnostics[0].message.contains("focus"));
}

#[test]
fn unmatched_requirement_is_e0904() {
    let Some(f) = fixture() else { return };
    let Err(BuildError::Diagnostics { diagnostics, .. }) =
        f.project(&f.dep("focus", "version = \"3\""))
    else {
        panic!("expected an error")
    };
    assert_eq!(diagnostics[0].code, "E0904");
}

#[test]
fn rev_pins_a_commit() {
    let Some(f) = fixture() else { return };
    let short = &f.commits[0][..10];
    let p = f
        .project(&f.dep("focus", &format!("rev = \"{short}\"")))
        .unwrap();
    assert_eq!(versions(&p), ["focus@1.0.0"]);
    assert!(p.libraries[0].source.ends_with(&f.commits[0]));
}

#[test]
fn lock_keeps_the_version_until_requirements_change() {
    let Some(f) = fixture() else { return };
    let dep = f.dep("focus", "version = \"1\"");
    let p = f.project(&dep).unwrap();
    f.save_lock(&p);
    release(&f.repo, "1.3.0");

    let p = f.project(&dep).unwrap();
    assert_eq!(versions(&p), ["focus@1.2.0"], "locked version kept");
    assert!(!p.lock_changed);

    std::fs::remove_file(f.root.join("march.lock")).unwrap();
    let p = f.project(&dep).unwrap();
    assert_eq!(
        versions(&p),
        ["focus@1.3.0"],
        "fresh resolution sees the new tag"
    );
}

#[test]
fn checksum_mismatch_for_a_locked_commit_is_e0907() {
    let Some(f) = fixture() else { return };
    let dep = f.dep("focus", "version = \"1\"");
    let p = f.project(&dep).unwrap();
    let mut lock: Lockfile = p.lock.clone();
    lock.libraries[0].checksum = "0".repeat(64);
    write(&f.root, "march.lock", &lock.to_toml());
    let Err(BuildError::Diagnostics { diagnostics, .. }) = f.project(&dep) else {
        panic!("expected a checksum error")
    };
    assert_eq!(diagnostics[0].code, "E0907");
}

#[test]
fn unreachable_repository_is_e0904() {
    let Some(f) = fixture() else { return };
    let libs = "x = { git = \"/does/not/exist\", version = \"1\" }\n";
    let Err(BuildError::Diagnostics { diagnostics, .. }) = f.project(libs) else {
        panic!("expected an error")
    };
    assert_eq!(diagnostics[0].code, "E0904");
}

#[test]
fn offline_loads_use_the_cache_only() {
    let Some(f) = fixture() else { return };
    let dep = f.dep("focus", "version = \"1\"");
    write(
        &f.root,
        "mod.toml",
        &format!("{MOD_TOML}\n[libraries]\n{dep}"),
    );
    let offline = LoadOptions {
        cache_dir: Some(f.cache.clone()),
        offline: true,
    };
    assert!(
        Project::load(&f.root, &offline).is_err(),
        "nothing cached: offline cannot clone"
    );
    let p = f.project(&dep).unwrap();
    f.save_lock(&p);
    let (p, _) = Project::load(&f.root, &offline).unwrap();
    assert_eq!(versions(&p), ["focus@1.2.0"]);
}
