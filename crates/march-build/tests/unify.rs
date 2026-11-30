use march_build::deps::{Requirement, UnifyError, compat_key, unify};
use march_project::lock::{LockedLib, Lockfile};
use semver::Version;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn reqs(list: &[&str]) -> Vec<Requirement> {
    list.iter()
        .map(|r| Requirement {
            req: r.parse().unwrap(),
            by: format!("by {r}"),
        })
        .collect()
}

fn candidates() -> Vec<Version> {
    [
        "1.0.0",
        "1.2.0",
        "1.4.1",
        "2.0.0",
        "0.3.1",
        "0.4.0",
        "3.0.0-beta.1",
    ]
    .iter()
    .map(|s| v(s))
    .collect()
}

#[test]
fn compat_keys_follow_cargo() {
    assert_eq!(compat_key(&v("1.4.1")), "1");
    assert_eq!(compat_key(&v("2.0.0")), "2");
    assert_eq!(compat_key(&v("0.3.2")), "0.3");
}

#[test]
fn one_version_per_major() {
    assert_eq!(
        unify(&reqs(&["1.2", "1.0"]), &candidates(), &[]).unwrap(),
        [v("1.4.1")]
    );
}

#[test]
fn majors_coexist() {
    assert_eq!(
        unify(&reqs(&["1", "2"]), &candidates(), &[]).unwrap(),
        [v("1.4.1"), v("2.0.0")]
    );
}

#[test]
fn zero_x_is_keyed_by_minor() {
    assert_eq!(
        unify(&reqs(&["0.3", "0.4"]), &candidates(), &[]).unwrap(),
        [v("0.3.1"), v("0.4.0")]
    );
}

#[test]
fn incompatible_requirements_in_one_major_conflict() {
    let err = unify(&reqs(&["=1.0.0", "1.2"]), &candidates(), &[]).unwrap_err();
    let UnifyError::Conflict {
        class,
        requirements,
    } = err
    else {
        panic!("{err:?}");
    };
    assert_eq!(class, "1");
    assert_eq!(requirements.len(), 2);
}

#[test]
fn no_candidate_is_no_match() {
    assert!(matches!(
        unify(&reqs(&["5"]), &candidates(), &[]),
        Err(UnifyError::NoMatch { .. })
    ));
}

#[test]
fn prereleases_are_ignored_unless_asked() {
    assert!(unify(&reqs(&["3"]), &candidates(), &[]).is_err());
    assert_eq!(
        unify(&reqs(&["3.0.0-beta.1"]), &candidates(), &[]).unwrap(),
        [v("3.0.0-beta.1")]
    );
}

#[test]
fn locked_version_is_kept_while_it_satisfies() {
    assert_eq!(
        unify(&reqs(&["1"]), &candidates(), &[v("1.2.0")]).unwrap(),
        [v("1.2.0")]
    );
    assert_eq!(
        unify(&reqs(&["1.4"]), &candidates(), &[v("1.2.0")]).unwrap(),
        [v("1.4.1")]
    );
}

#[test]
fn locked_version_works_without_candidates() {
    assert_eq!(
        unify(&reqs(&["1.1"]), &[], &[v("1.2.0")]).unwrap(),
        [v("1.2.0")]
    );
}

#[test]
fn lockfile_round_trips() {
    let lock = Lockfile {
        libraries: vec![
            LockedLib {
                name: "focus-utils".into(),
                version: v("1.4.1"),
                source: "git+https://example.com/f#9f8e7d6c".into(),
                checksum: "ab".repeat(32),
            },
            LockedLib {
                name: "focus-utils".into(),
                version: v("2.0.0"),
                source: "path+../f2".into(),
                checksum: "cd".repeat(32),
            },
        ],
    };
    let text = lock.to_toml();
    assert!(text.contains("[[library]]"), "{text}");
    assert_eq!(Lockfile::parse(&text).unwrap(), lock);
}
