//! Git libraries, by shelling out to `git`.
//!
//! Cache layout below `<cache>/git/`:
//! - `db/<key>`: a bare clone per URL, fetched when new versions are needed;
//! - `checkouts/<key>/<commit>`: one working copy per commit, read-only use.

use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DONE_MARKER: &str = ".march-checkout-ok";

pub struct GitCache {
    root: PathBuf,
    /// URLs already fetched in this run (fetch at most once).
    fetched: RefCell<HashSet<String>>,
    /// Never touch the network: `update` fails instead.
    offline: bool,
}

fn git<I, S>(args: I) -> Result<String, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<_> = args.into_iter().map(|a| a.as_ref().to_owned()).collect();
    let out = Command::new("git")
        .args(&args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .map_err(|e| format!("could not run `git` ({e}); is git installed and on PATH?"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let shown: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
        Err(format!(
            "`git {}` failed: {}",
            shown.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Parses `v1.2.3` / `1.2.3` tag names.
pub fn tag_version(tag: &str) -> Option<semver::Version> {
    semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

impl GitCache {
    pub fn new(cache_dir: &Path) -> GitCache {
        GitCache {
            root: cache_dir.join("git"),
            fetched: RefCell::default(),
            offline: false,
        }
    }

    /// The same cache, without network access when `offline`.
    pub fn offline(mut self, offline: bool) -> GitCache {
        self.offline = offline;
        self
    }

    /// Folder name for a URL: last path segment + hash, so different URLs
    /// never share a folder.
    fn key(url: &str) -> String {
        let last: String = url
            .trim_end_matches('/')
            .trim_end_matches(".git")
            .rsplit(['/', '\\', ':'])
            .next()
            .unwrap_or("repo")
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let hash: String = Sha256::digest(url.as_bytes())[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        format!("{last}-{hash}")
    }

    fn db(&self, url: &str) -> PathBuf {
        self.root.join("db").join(Self::key(url))
    }

    fn git_dir(&self, url: &str) -> Vec<std::ffi::OsString> {
        vec!["--git-dir".into(), self.db(url).into_os_string()]
    }

    /// Clones or fetches `url` (once per run).
    pub fn update(&self, url: &str) -> Result<(), String> {
        if self.fetched.borrow().contains(url) {
            return Ok(());
        }
        if self.offline {
            return Err(format!(
                "{url} is not in the library cache (offline: run `march build` to fetch it)"
            ));
        }
        let db = self.db(url);
        if db.is_dir() {
            let mut args = self.git_dir(url);
            args.extend(
                ["fetch", "--quiet", "--force", "--prune", "--tags", "origin"].map(Into::into),
            );
            args.push("+refs/heads/*:refs/heads/*".into());
            git(args)?;
        } else {
            fs::create_dir_all(db.parent().expect("has parent")).map_err(|e| e.to_string())?;
            let tmp = db.with_extension(format!("tmp{}", std::process::id()));
            let _ = fs::remove_dir_all(&tmp);
            git([
                OsStr::new("clone"),
                OsStr::new("--bare"),
                OsStr::new("--quiet"),
                OsStr::new("--"),
                OsStr::new(url),
                tmp.as_os_str(),
            ])?;
            fs::rename(&tmp, &db).map_err(|e| e.to_string())?;
        }
        self.fetched.borrow_mut().insert(url.to_owned());
        Ok(())
    }

    /// Clones if there is no local copy yet.
    fn ensure(&self, url: &str) -> Result<(), String> {
        if self.db(url).is_dir() {
            Ok(())
        } else {
            self.update(url)
        }
    }

    /// Semver tags and the commits they point to.
    pub fn tags(&self, url: &str) -> Result<Vec<(semver::Version, String)>, String> {
        self.ensure(url)?;
        let mut args = self.git_dir(url);
        args.extend(
            [
                "for-each-ref",
                "--format=%(refname:short) %(objectname) %(*objectname)",
                "refs/tags",
            ]
            .map(Into::into),
        );
        let out = git(args)?;
        Ok(out
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let version = tag_version(parts.next()?)?;
                let object = parts.next()?;
                // Annotated tags: the peeled commit comes third.
                let commit = parts.next().unwrap_or(object);
                Some((version, commit.to_owned()))
            })
            .collect())
    }

    /// Full commit id for `rev` if the local copy has it.
    pub fn commit_of(&self, url: &str, rev: &str) -> Option<String> {
        let mut args = self.git_dir(url);
        args.extend(["rev-parse", "--verify", "--quiet"].map(Into::into));
        args.push(format!("{rev}^{{commit}}").into());
        git(args).ok().map(|s| s.trim().to_owned())
    }

    /// Commit id for `rev`, fetching once if it is not known locally.
    pub fn resolve_rev(&self, url: &str, rev: &str) -> Result<String, String> {
        self.ensure(url)?;
        if let Some(c) = self.commit_of(url, rev) {
            return Ok(c);
        }
        self.update(url)?;
        self.commit_of(url, rev)
            .ok_or_else(|| format!("{url} has no commit, branch or tag `{rev}`"))
    }

    /// A working copy of `commit`.
    pub fn checkout(&self, url: &str, commit: &str) -> Result<PathBuf, String> {
        let dir = self
            .root
            .join("checkouts")
            .join(Self::key(url))
            .join(commit);
        if dir.join(DONE_MARKER).is_file() {
            return Ok(dir);
        }
        self.ensure(url)?;
        if self.commit_of(url, commit).is_none() {
            self.update(url)?;
        }
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        fs::create_dir_all(dir.parent().expect("has parent")).map_err(|e| e.to_string())?;
        git([
            OsStr::new("clone"),
            OsStr::new("--quiet"),
            OsStr::new("--no-checkout"),
            OsStr::new("--"),
            self.db(url).as_os_str(),
            dir.as_os_str(),
        ])?;
        git([
            OsStr::new("-C"),
            dir.as_os_str(),
            OsStr::new("checkout"),
            OsStr::new("--quiet"),
            OsStr::new("--detach"),
            OsStr::new(commit),
        ])?;
        fs::write(dir.join(DONE_MARKER), commit).map_err(|e| e.to_string())?;
        Ok(dir)
    }
}
