//! Resolving `[libraries]` (and the `[libraries]` of libraries) to folders
//! on disk, one version per (name, compatibility class), recorded in
//! `march.lock`.

use super::checksum::checksum;
use super::git::GitCache;
use super::library::{LIBRARY_FILE, LibraryManifest, check_dep};
use super::unify::{Requirement, UnifyError, compat_key, unify};
use crate::codes;
use crate::source::{manifest_span, toml_key_span};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_project::lock::{LockedLib, Lockfile};
use march_project::manifest::LibDep;
use semver::Version;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ResolveOptions {
    /// Where git libraries are cloned (`<cache>/git/…`).
    pub cache_dir: PathBuf,
    /// Only what the cache already has (no clone, no fetch).
    pub offline: bool,
}

/// A library selected for this build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLibrary {
    /// Key in `[libraries]`; used in name prefixes.
    pub name: String,
    pub version: Version,
    /// Folder holding `march-lib.toml` and `src/`.
    pub root: PathBuf,
    /// Lock source: `git+<url>#<commit>` or `path+<relative path>`.
    pub source: String,
    pub checksum: String,
    /// How diagnostics show this library's files: the relative path for path
    /// libraries, `<name>@<version>` for git libraries.
    pub display_root: String,
}

#[derive(Debug, Clone)]
pub struct Resolution {
    /// Sorted by (name, version).
    pub libraries: Vec<ResolvedLibrary>,
    pub lock: Lockfile,
}

/// One `[libraries]` entry, in `mod.toml` or a library manifest.
#[derive(Debug, Clone)]
struct Request {
    name: String,
    dep: LibDep,
    /// Folder that relative `path`s are resolved against.
    base: PathBuf,
    /// The requester is a git library (no path dependencies allowed).
    from_git: bool,
    by: String,
    span: Span,
}

#[derive(Debug, Clone)]
struct Selected {
    lib: ResolvedLibrary,
    is_git: bool,
    manifest: LibraryManifest,
}

/// Where a requested library was found.
struct Found {
    root: PathBuf,
    source: String,
    display_root: String,
}

impl Found {
    fn git(root: PathBuf, url: &str, commit: &str) -> Found {
        Found {
            root,
            source: format!("git+{url}#{commit}"),
            display_root: String::new(),
        }
    }
}

const MAX_ROUNDS: usize = 32;

fn err(code: &'static str, span: Span, message: String) -> Diagnostic {
    Diagnostic::error(code, message, span)
}

/// Relative path from `from` to `to` (both absolute, canonical), `/`-separated.
fn relative(from: &Path, to: &Path) -> String {
    let a: Vec<Component> = from.components().collect();
    let b: Vec<Component> = to.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        return to.to_string_lossy().replace('\\', "/");
    }
    let mut parts: Vec<String> = vec!["..".to_owned(); a.len() - common];
    parts.extend(
        b[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    }
}

fn read_manifest(root: &Path) -> Result<LibraryManifest, String> {
    let path = root.join(LIBRARY_FILE);
    let text =
        fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    LibraryManifest::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

struct Resolver<'a> {
    project_root: PathBuf,
    lock: &'a Lockfile,
    git: GitCache,
}

impl Resolver<'_> {
    fn locked_git(&self, name: &str, url: &str) -> Vec<(Version, String)> {
        let prefix = format!("git+{url}#");
        self.lock
            .libraries
            .iter()
            .filter(|l| l.name == name)
            .filter_map(|l| {
                l.source
                    .strip_prefix(&prefix)
                    .map(|c| (l.version.clone(), c.to_owned()))
            })
            .collect()
    }

    fn finish(
        &self,
        r: &Request,
        found: Found,
        expected: Option<&Version>,
    ) -> Result<Selected, Diagnostic> {
        let name = &r.name;
        let Found {
            root,
            source,
            display_root,
        } = found;
        let is_git = source.starts_with("git+");
        let manifest =
            read_manifest(&root).map_err(|e| err(codes::LIBRARY_UNRESOLVED, r.span, e))?;
        let version = manifest.library.version.clone();
        if let Some(expected) = expected
            && *expected != version
        {
            return Err(err(
                codes::LIBRARY_UNRESOLVED,
                r.span,
                format!(
                    "library `{name}`: tag for {expected} has {LIBRARY_FILE} version {version}"
                ),
            ));
        }
        if let Some(req) = &r.dep.version
            && !req.matches(&version)
        {
            return Err(err(
                codes::LIBRARY_UNRESOLVED,
                r.span,
                format!(
                    "library `{name}` at {} is version {version}, which does not match `{req}`{}",
                    root.display(),
                    by_suffix(&r.by)
                ),
            ));
        }
        let checksum =
            checksum(&root).map_err(|e| err(codes::LIBRARY_UNRESOLVED, r.span, e.to_string()))?;
        Ok(Selected {
            lib: ResolvedLibrary {
                name: name.to_owned(),
                display_root: if is_git {
                    format!("{name}@{version}")
                } else {
                    display_root
                },
                version,
                root,
                source,
                checksum,
            },
            is_git,
            manifest,
        })
    }

    fn path_dep(&self, r: &Request, path: &Path) -> Result<Selected, Diagnostic> {
        if r.from_git {
            return Err(err(
                codes::LIBRARY_UNRESOLVED,
                r.span,
                format!(
                    "library `{}`{}: git libraries cannot have path dependencies",
                    r.name,
                    by_suffix(&r.by)
                ),
            ));
        }
        let dir = r.base.join(path);
        let dir = fs::canonicalize(&dir).map_err(|e| {
            err(
                codes::LIBRARY_UNRESOLVED,
                r.span,
                format!("library `{}`: cannot open {}: {e}", r.name, dir.display()),
            )
        })?;
        let rel = relative(&self.project_root, &dir);
        let found = Found {
            root: dir,
            source: format!("path+{rel}"),
            display_root: rel,
        };
        self.finish(r, found, None)
    }

    fn rev_dep(&self, r: &Request, url: &str, rev: &str) -> Result<Selected, Diagnostic> {
        let fail = |e: String| {
            err(
                codes::LIBRARY_UNRESOLVED,
                r.span,
                format!("library `{}`: {e}", r.name),
            )
        };
        let locked = self
            .locked_git(&r.name, url)
            .into_iter()
            .find(|(_, c)| c.starts_with(rev));
        let commit = match locked {
            Some((_, c)) => c,
            None => self.git.resolve_rev(url, rev).map_err(fail)?,
        };
        let root = self.git.checkout(url, &commit).map_err(fail)?;
        self.finish(r, Found::git(root, url, &commit), None)
    }

    /// All version requirements on one library from one URL.
    fn version_deps(
        &self,
        name: &str,
        url: &str,
        reqs: &[&Request],
    ) -> Result<Vec<Selected>, Diagnostic> {
        let span = reqs[0].span;
        let fail = |e: String| {
            err(
                codes::LIBRARY_UNRESOLVED,
                span,
                format!("library `{name}`: {e}"),
            )
        };
        let requirements: Vec<Requirement> = reqs
            .iter()
            .map(|r| Requirement {
                req: r.dep.version.clone().expect("version requirement"),
                by: r.by.clone(),
            })
            .collect();
        let locked = self.locked_git(name, url);
        let locked_versions: Vec<Version> = locked.iter().map(|(v, _)| v.clone()).collect();
        let (versions, tags) = match unify(&requirements, &[], &locked_versions) {
            Ok(v) => (v, Vec::new()),
            Err(_) => {
                self.git.update(url).map_err(fail)?;
                let tags = self.git.tags(url).map_err(fail)?;
                let candidates: Vec<Version> = tags.iter().map(|(v, _)| v.clone()).collect();
                let versions = unify(&requirements, &candidates, &locked_versions)
                    .map_err(|e| unify_diagnostic(name, span, e))?;
                (versions, tags)
            }
        };
        let mut out = Vec::new();
        for v in versions {
            let commit = locked
                .iter()
                .chain(&tags)
                .find(|(lv, _)| *lv == v)
                .map(|(_, c)| c.clone())
                .expect("selected version has a commit");
            let root = self.git.checkout(url, &commit).map_err(fail)?;
            // Check against requirements of this class only.
            let req = reqs
                .iter()
                .find(|r| r.dep.version.as_ref().is_some_and(|q| q.matches(&v)))
                .expect("selected version matches a requirement");
            let mut plain = (*req).clone();
            plain.dep.version = None;
            out.push(self.finish(&plain, Found::git(root, url, &commit), Some(&v))?);
        }
        Ok(out)
    }

    /// One selection per (name, class) for the given requests.
    fn select(&self, requests: &[Request]) -> Result<Vec<Selected>, Vec<Diagnostic>> {
        let mut by_name: BTreeMap<&str, Vec<&Request>> = BTreeMap::new();
        for r in requests {
            by_name.entry(&r.name).or_default().push(r);
        }
        let mut diags = Vec::new();
        let mut out = Vec::new();
        for (name, reqs) in by_name {
            let mut picked: Vec<Selected> = Vec::new();
            let mut versioned: BTreeMap<&str, Vec<&Request>> = BTreeMap::new();
            for r in &reqs {
                if let Err(e) = check_dep(name, &r.dep) {
                    diags.push(err(
                        codes::INVALID_PROJECT_FILE,
                        r.span,
                        format!("{e}{}", by_suffix(&r.by)),
                    ));
                    continue;
                }
                let result = match (&r.dep.git, &r.dep.path, &r.dep.rev) {
                    (Some(url), _, Some(rev)) => self.rev_dep(r, url, rev).map(|s| vec![s]),
                    (Some(url), _, None) => {
                        versioned.entry(url).or_default().push(r);
                        continue;
                    }
                    (None, Some(path), _) => self.path_dep(r, path).map(|s| vec![s]),
                    (None, None, _) => unreachable!("checked above"),
                };
                match result {
                    Ok(s) => picked.extend(s),
                    Err(d) => diags.push(d),
                }
            }
            for (url, group) in versioned {
                match self.version_deps(name, url, &group) {
                    Ok(s) => picked.extend(s),
                    Err(d) => diags.push(d),
                }
            }
            // One source per (name, class).
            let mut classes: BTreeMap<String, Selected> = BTreeMap::new();
            for s in picked {
                let class = compat_key(&s.lib.version);
                match classes.get(&class) {
                    Some(prev) if prev.lib.source != s.lib.source => {
                        let span = reqs[0].span;
                        diags.push(
                            err(
                                codes::LIBRARY_CONFLICT,
                                span,
                                format!(
                                    "library `{name}` {}: required from two sources ({} and {})",
                                    class_label(&class),
                                    prev.lib.source,
                                    s.lib.source
                                ),
                            )
                            .with_help("one compatible version of a library is used per build; make the requirements agree"),
                        );
                    }
                    Some(_) => {}
                    None => {
                        classes.insert(class, s);
                    }
                }
            }
            out.extend(classes.into_values());
        }
        if diags.is_empty() {
            Ok(out)
        } else {
            Err(diags)
        }
    }
}

fn by_suffix(by: &str) -> String {
    if by == "mod.toml" {
        String::new()
    } else {
        format!(" (required by {by})")
    }
}

fn class_label(class: &str) -> String {
    format!("{class}.x")
}

fn unify_diagnostic(name: &str, span: Span, e: UnifyError) -> Diagnostic {
    match e {
        UnifyError::NoMatch { req, by } => err(
            codes::LIBRARY_UNRESOLVED,
            span,
            format!(
                "library `{name}`: no tagged version matches `{req}`{}",
                by_suffix(&by)
            ),
        ),
        UnifyError::Conflict {
            class,
            requirements,
        } => {
            let list: Vec<String> = requirements
                .iter()
                .map(|(req, by)| format!("`{req}` ({by})"))
                .collect();
            err(
                codes::LIBRARY_CONFLICT,
                span,
                format!(
                    "library `{name}` {}: no version satisfies {}",
                    class_label(&class),
                    list.join(" and ")
                ),
            )
            .with_help("all requirements on one major version resolve to a single version")
        }
    }
}

/// Resolves the project's `[libraries]` and their dependencies.
/// `manifest_text` is `mod.toml` (`FileId(0)`), used to point at entries.
pub fn resolve_libraries(
    project_root: &Path,
    libraries: &BTreeMap<String, LibDep>,
    manifest_text: &str,
    lock: &Lockfile,
    opts: &ResolveOptions,
) -> Result<Resolution, Vec<Diagnostic>> {
    let project_root = fs::canonicalize(project_root).unwrap_or_else(|_| project_root.to_owned());
    let resolver = Resolver {
        project_root: project_root.clone(),
        lock,
        git: GitCache::new(&opts.cache_dir).offline(opts.offline),
    };
    let root_requests: Vec<Request> = libraries
        .iter()
        .map(|(name, dep)| Request {
            name: name.clone(),
            dep: dep.clone(),
            base: project_root.clone(),
            from_git: false,
            by: "mod.toml".to_owned(),
            span: toml_key_span(manifest_text, "libraries", name)
                .map_or(manifest_span(), |(s, e)| Span::new(FileId(0), s, e)),
        })
        .collect();

    let mut selected = resolver.select(&root_requests)?;
    let mut rounds = 0;
    loop {
        let mut requests = root_requests.clone();
        for s in &selected {
            for (name, dep) in &s.manifest.libraries {
                requests.push(Request {
                    name: name.clone(),
                    dep: dep.clone(),
                    base: s.lib.root.clone(),
                    from_git: s.is_git,
                    by: format!("{} {}", s.lib.name, s.lib.version),
                    span: manifest_span(),
                });
            }
        }
        let next = resolver.select(&requests)?;
        let same =
            next.len() == selected.len() && next.iter().zip(&selected).all(|(a, b)| a.lib == b.lib);
        selected = next;
        if same {
            break;
        }
        rounds += 1;
        if rounds > MAX_ROUNDS {
            return Err(vec![err(
                codes::LIBRARY_CONFLICT,
                manifest_span(),
                "library versions keep changing while resolving dependencies".to_owned(),
            )]);
        }
    }

    let mut libraries: Vec<ResolvedLibrary> = selected.into_iter().map(|s| s.lib).collect();
    libraries.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));

    let mut diags = Vec::new();
    for lib in &libraries {
        if let Some(old) = lock
            .libraries
            .iter()
            .find(|l| l.name == lib.name && l.version == lib.version && l.source == lib.source)
            && lib.source.starts_with("git+")
            && old.checksum != lib.checksum
        {
            diags.push(
                err(
                    codes::CHECKSUM_MISMATCH,
                    manifest_span(),
                    format!(
                        "library `{}` {} does not match the checksum in march.lock",
                        lib.name, lib.version
                    ),
                )
                .with_help(format!(
                    "the cached copy at {} was modified, or the commit changed; delete it to fetch again",
                    lib.root.display()
                )),
            );
        }
    }
    if !diags.is_empty() {
        return Err(diags);
    }

    let lock = Lockfile {
        libraries: libraries
            .iter()
            .map(|l| LockedLib {
                name: l.name.clone(),
                version: l.version.clone(),
                source: l.source.clone(),
                checksum: l.checksum.clone(),
            })
            .collect(),
    };
    Ok(Resolution { libraries, lock })
}

/// `$MARCH_CACHE_DIR`, else the OS user cache folder + `/march`.
pub fn default_cache_dir() -> PathBuf {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = env("MARCH_CACHE_DIR") {
        return dir;
    }
    let base = if cfg!(windows) {
        env("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Caches"))
    } else {
        env("XDG_CACHE_HOME").or_else(|| env("HOME").map(|h| h.join(".cache")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("march")
}
