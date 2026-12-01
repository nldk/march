//! ▶ Play, Build and friends with a fake game pack, a fake compiler, a temp
//! mod folder and a launcher that only records (spec §5.4).

use march_build::install::MARKER;
use march_build::variant::VariantSpec;
use march_studio::jobs::{DiagSource, JobEvent, JobKind, JobRequest, run_job};
use march_studio::testing::{APP_ID, project, toolchain};
use std::fs;
use std::path::Path;

fn request(kind: JobKind, root: &Path, mod_dir: Option<&Path>) -> JobRequest {
    JobRequest {
        kind,
        project: root.to_owned(),
        variant: VariantSpec::Default,
        game_dir: None,
        mod_dir: mod_dir.map(Path::to_owned),
    }
}

fn run(req: &JobRequest) -> (Vec<JobEvent>, Vec<Option<u64>>) {
    let (tc, launcher) = toolchain();
    let mut events = Vec::new();
    run_job(req, &tc, &mut |e| events.push(e));
    let launched = launcher.launched.lock().unwrap().clone();
    (events, launched)
}

fn done(events: &[JobEvent]) -> Option<(bool, String)> {
    events.iter().find_map(|e| match e {
        JobEvent::Done { ok, summary } => Some((*ok, summary.clone())),
        _ => None,
    })
}

#[test]
fn play_builds_installs_and_launches() {
    let p = project(&[("src/main.march", "event A {}\n")]);
    let mods = tempfile::tempdir().unwrap();
    let (events, launched) = run(&request(
        JobKind::Play { force: false },
        p.path(),
        Some(mods.path()),
    ));
    assert_eq!(done(&events).map(|d| d.0), Some(true), "{events:#?}");
    assert!(events.contains(&JobEvent::Launched));
    assert_eq!(launched, [Some(APP_ID)]);
    assert!(mods.path().join("widgets").join(MARKER).is_file());
    assert_eq!(
        fs::read_to_string(mods.path().join("widgets/out/main.txt")).unwrap(),
        "event A {}\n"
    );
    assert!(mods.path().join("widgets.mod").is_file());
    assert!(p.path().join("target/default/widgets").is_dir());
}

#[test]
fn play_asks_before_replacing_foreign_mod() {
    let p = project(&[("src/main.march", "event A {}\n")]);
    let mods = tempfile::tempdir().unwrap();
    fs::create_dir_all(mods.path().join("widgets")).unwrap();
    fs::write(mods.path().join("widgets/precious.txt"), "hand made").unwrap();
    let (events, launched) = run(&request(
        JobKind::Play { force: false },
        p.path(),
        Some(mods.path()),
    ));
    assert!(
        events.contains(&JobEvent::NeedsForce(vec![mods.path().join("widgets")])),
        "{events:#?}"
    );
    assert_eq!(done(&events), None, "stops to ask, does not finish");
    assert!(launched.is_empty());
    assert_eq!(
        fs::read_to_string(mods.path().join("widgets/precious.txt")).unwrap(),
        "hand made"
    );
    assert!(!mods.path().join("widgets").join(MARKER).exists());
}

#[test]
fn play_with_force_replaces() {
    let p = project(&[("src/main.march", "event A {}\n")]);
    let mods = tempfile::tempdir().unwrap();
    fs::create_dir_all(mods.path().join("widgets")).unwrap();
    fs::write(mods.path().join("widgets/precious.txt"), "hand made").unwrap();
    let (events, launched) = run(&request(
        JobKind::Play { force: true },
        p.path(),
        Some(mods.path()),
    ));
    assert_eq!(done(&events).map(|d| d.0), Some(true), "{events:#?}");
    assert!(!mods.path().join("widgets/precious.txt").exists());
    assert!(mods.path().join("widgets").join(MARKER).is_file());
    assert_eq!(launched, [Some(APP_ID)]);
}

#[test]
fn play_with_errors_does_not_install() {
    let p = project(&[("src/main.march", "event A {}\n// ERROR here\n")]);
    let mods = tempfile::tempdir().unwrap();
    let (events, launched) = run(&request(
        JobKind::Play { force: false },
        p.path(),
        Some(mods.path()),
    ));
    let (ok, summary) = done(&events).unwrap();
    assert!(!ok);
    assert!(summary.contains("1 error"), "{summary}");
    assert!(launched.is_empty());
    assert!(fs::read_dir(mods.path()).unwrap().next().is_none());
}

#[test]
fn play_without_mod_dir_explains() {
    let p = project(&[("src/main.march", "event A {}\n")]);
    let (events, launched) = run(&request(JobKind::Play { force: false }, p.path(), None));
    let (ok, summary) = done(&events).unwrap();
    assert!(!ok);
    assert!(summary.contains("Settings"), "{summary}");
    assert!(launched.is_empty());
}

#[test]
fn build_reports_diagnostics_with_file_and_line() {
    let p = project(&[("src/main.march", "event A {}\n  ERROR\n")]);
    let (events, launched) = run(&request(JobKind::Build, p.path(), None));
    let diags = events
        .iter()
        .find_map(|e| match e {
            JobEvent::Diagnostics(DiagSource::Build, d) => Some(d.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(diags.len(), 1);
    let d = &diags[0];
    assert_eq!(d.code, "E9999");
    assert_eq!(d.file.as_deref(), Some(Path::new("src/main.march")));
    assert_eq!((d.line, d.col), (2, 3));
    assert_eq!(d.location, "src/main.march:2:3");
    assert!(launched.is_empty());
}

#[test]
fn build_writes_target_and_does_not_launch() {
    let p = project(&[("src/main.march", "event A {}\n")]);
    let (events, launched) = run(&request(JobKind::Build, p.path(), None));
    assert_eq!(done(&events).map(|d| d.0), Some(true), "{events:#?}");
    assert!(
        p.path()
            .join("target/default/widgets/out/main.txt")
            .is_file()
    );
    assert!(launched.is_empty());
}

#[test]
fn named_variant_builds_into_its_folder() {
    let p = project(&[("src/main.march", "event A {}\n")]);
    let mut req = request(JobKind::Build, p.path(), None);
    req.variant = VariantSpec::Named("extra".into());
    let (events, _) = run(&req);
    assert_eq!(done(&events).map(|d| d.0), Some(true), "{events:#?}");
    assert!(p.path().join("target/extra/widgets").is_dir());
}

#[test]
fn not_a_project_is_an_error_not_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let (events, _) = run(&request(JobKind::Build, dir.path(), None));
    let (ok, summary) = done(&events).unwrap();
    assert!(!ok);
    assert!(summary.contains("mod.toml"), "{summary}");
}
