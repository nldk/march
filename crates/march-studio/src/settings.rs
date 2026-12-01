//! User settings and recent projects, kept in eframe's storage (per user,
//! not per project).

use march_studio_ui::ThemeKind;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const SETTINGS_KEY: &str = "march-studio.settings";
pub const RECENT_KEY: &str = "march-studio.recent";
const MAX_RECENT: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    #[default]
    Wartime,
    Slate,
}

impl ThemeChoice {
    pub fn kind(self) -> ThemeKind {
        match self {
            ThemeChoice::Wartime => ThemeKind::Wartime,
            ThemeChoice::Slate => ThemeKind::Slate,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::Wartime => "Wartime",
            ThemeChoice::Slate => "Slate",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Game install folder; detected by the game pack when `None`.
    pub game_dir: Option<PathBuf>,
    /// Mod folder ▶ Play installs into; the game pack's default when `None`.
    pub mod_dir: Option<PathBuf>,
    pub theme: ThemeChoice,
    /// Save unsaved files every 2 minutes and when the window loses focus.
    pub autosave: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            game_dir: None,
            mod_dir: None,
            theme: ThemeChoice::Wartime,
            autosave: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentProject {
    pub path: PathBuf,
    /// The mod's display name when last opened.
    pub name: String,
    /// Seconds since the Unix epoch.
    pub opened: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RecentProjects {
    pub entries: Vec<RecentProject>,
}

impl RecentProjects {
    /// Moves `path` to the top (adding it if new); keeps at most 10.
    pub fn touch(&mut self, path: &Path, name: &str, now: u64) {
        self.entries.retain(|e| e.path != path);
        self.entries.insert(
            0,
            RecentProject {
                path: path.to_owned(),
                name: name.to_owned(),
                opened: now,
            },
        );
        self.entries.truncate(MAX_RECENT);
    }

    pub fn remove(&mut self, path: &Path) {
        self.entries.retain(|e| e.path != path);
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// "just now", "5 minutes ago", "3 days ago".
pub fn ago(then: u64, now: u64) -> String {
    let s = now.saturating_sub(then);
    let (n, unit) = match s {
        0..60 => return "just now".to_owned(),
        60..3600 => (s / 60, "minute"),
        3600..86400 => (s / 3600, "hour"),
        _ => (s / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_projects_dedupe_and_cap() {
        let mut r = RecentProjects::default();
        for i in 0..12 {
            r.touch(Path::new(&format!("/p{i}")), "p", i);
        }
        assert_eq!(r.entries.len(), 10);
        assert_eq!(r.entries[0].path, Path::new("/p11"));
        r.touch(Path::new("/p5"), "renamed", 99);
        assert_eq!(r.entries.len(), 10);
        assert_eq!(r.entries[0].name, "renamed");
        assert_eq!(
            r.entries
                .iter()
                .filter(|e| e.path == Path::new("/p5"))
                .count(),
            1
        );
        r.remove(Path::new("/p5"));
        assert_eq!(r.entries.len(), 9);
    }

    #[test]
    fn settings_default_to_wartime_with_autosave() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, Settings::default());
        assert!(s.autosave);
        assert_eq!(s.theme, ThemeChoice::Wartime);
    }

    #[test]
    fn ago_reads_naturally() {
        assert_eq!(ago(100, 110), "just now");
        assert_eq!(ago(0, 60), "1 minute ago");
        assert_eq!(ago(0, 7200), "2 hours ago");
        assert_eq!(ago(0, 3 * 86400), "3 days ago");
    }
}
