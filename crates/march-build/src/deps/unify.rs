//! Cargo-style version unification: all requirements whose best match falls
//! in one compatibility class (same major; below 1.0 same minor) resolve to
//! one version; different classes coexist.

use semver::{Version, VersionReq};
use std::collections::BTreeMap;

/// The compatibility class of a version: `"1"` for 1.x, `"0.3"` for 0.3.x.
/// Matches the version part of library name prefixes (contract 3 §5).
pub fn compat_key(v: &Version) -> String {
    if v.major == 0 {
        format!("0.{}", v.minor)
    } else {
        v.major.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    pub req: VersionReq,
    /// Who asked, for messages: `mod.toml`, `helper 0.1.0`.
    pub by: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnifyError {
    /// No candidate matches this requirement at all.
    NoMatch { req: String, by: String },
    /// Requirements in one class have no common version: (req, by) pairs.
    Conflict {
        class: String,
        requirements: Vec<(String, String)>,
    },
}

/// Picks one version per compatibility class. `locked` versions (from
/// `march.lock`) win while they satisfy every requirement of their class;
/// otherwise the highest satisfying candidate is chosen. Result is sorted.
pub fn unify(
    reqs: &[Requirement],
    candidates: &[Version],
    locked: &[Version],
) -> Result<Vec<Version>, UnifyError> {
    let best = |r: &Requirement| -> Option<Version> {
        locked
            .iter()
            .filter(|v| r.req.matches(v))
            .max()
            .or_else(|| candidates.iter().filter(|v| r.req.matches(v)).max())
            .cloned()
    };
    let mut classes: BTreeMap<String, Vec<&Requirement>> = BTreeMap::new();
    for r in reqs {
        let Some(v) = best(r) else {
            return Err(UnifyError::NoMatch {
                req: r.req.to_string(),
                by: r.by.clone(),
            });
        };
        classes.entry(compat_key(&v)).or_default().push(r);
    }
    let mut out = Vec::new();
    for (class, group) in classes {
        let fits = |v: &&Version| compat_key(v) == class && group.iter().all(|r| r.req.matches(v));
        let pick = locked
            .iter()
            .filter(fits)
            .max()
            .or_else(|| candidates.iter().filter(fits).max());
        match pick {
            Some(v) => out.push(v.clone()),
            None => {
                return Err(UnifyError::Conflict {
                    class,
                    requirements: group
                        .iter()
                        .map(|r| (r.req.to_string(), r.by.clone()))
                        .collect(),
                });
            }
        }
    }
    out.sort();
    Ok(out)
}
