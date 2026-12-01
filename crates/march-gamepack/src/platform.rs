//! Platform knowledge shared by game packs, the build tool and the Studio:
//! the user's folders, Steam libraries and starting a game through Steam.
//!
//! Every decision is a pure function of its inputs (OS, environment,
//! Windows known folders, registry values), so all three OSes are tested on
//! any host; the `current()` functions only gather the real inputs.

use crate::Os;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Environment lookup (`std::env::var_os` outside tests).
pub type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// Folders the OS reports through an API rather than the environment.
/// On Windows these are the known folders (`SHGetKnownFolderPath`), which
/// follow redirection, e.g. Documents moved into OneDrive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownFolders {
    /// The user's home (Windows: `FOLDERID_Profile`; Unix: `$HOME` or the
    /// password database).
    pub profile: Option<PathBuf>,
    /// Windows: `FOLDERID_Documents`.
    pub documents: Option<PathBuf>,
    /// Windows: `FOLDERID_LocalAppData`.
    pub local_app_data: Option<PathBuf>,
}

impl KnownFolders {
    pub fn current() -> KnownFolders {
        if cfg!(windows) {
            KnownFolders {
                profile: dirs::home_dir(),
                documents: dirs::document_dir(),
                local_app_data: dirs::data_local_dir(),
            }
        } else {
            KnownFolders {
                profile: dirs::home_dir(),
                ..KnownFolders::default()
            }
        }
    }
}

/// The user's folders MARCH needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserDirs {
    pub home: Option<PathBuf>,
    /// The Documents folder (Paradox games keep mods below it on Windows
    /// and macOS).
    pub documents: Option<PathBuf>,
    /// The per-user cache folder: `$XDG_CACHE_HOME` or `~/.cache` (Linux),
    /// `~/Library/Caches` (macOS), `%LOCALAPPDATA%` (Windows).
    pub cache: Option<PathBuf>,
}

impl UserDirs {
    /// This user's folders on this system.
    pub fn current() -> UserDirs {
        UserDirs::resolve(
            Os::current(),
            &|k| std::env::var_os(k),
            &KnownFolders::current(),
        )
    }

    /// The folders for `os` from its environment and known folders.
    pub fn resolve(os: Os, env: Env, known: &KnownFolders) -> UserDirs {
        let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        // Unix variables only count when absolute: `starts_with('/')`
        // rather than `is_absolute`, which would judge by the host's rules.
        let unix_var = |k: &str| var(k).filter(|p| p.to_string_lossy().starts_with('/'));
        match os {
            Os::Windows => {
                // Not HOME: Git Bash and MSYS set it to `/c/Users/<name>`.
                let home = var("USERPROFILE").or_else(|| known.profile.clone());
                UserDirs {
                    documents: known
                        .documents
                        .clone()
                        .or_else(|| home.as_ref().map(|h| h.join("Documents"))),
                    cache: var("LOCALAPPDATA").or_else(|| known.local_app_data.clone()),
                    home,
                }
            }
            Os::Linux | Os::MacOs => {
                let home = unix_var("HOME").or_else(|| known.profile.clone());
                let cache = match os {
                    Os::MacOs => home.as_ref().map(|h| join_rel(h, "Library/Caches")),
                    _ => unix_var("XDG_CACHE_HOME")
                        .or_else(|| home.as_ref().map(|h| h.join(".cache"))),
                };
                UserDirs {
                    documents: home.as_ref().map(|h| h.join("Documents")),
                    cache,
                    home,
                }
            }
        }
    }
}

/// A folder given relative to the user's home in a pack manifest (e.g.
/// `[mod_dir]` in `pack.toml`). A leading `Documents/` means the user's
/// Documents folder, which on Windows may be redirected (OneDrive).
pub fn resolve_user_path(rel: &str, dirs: &UserDirs) -> Option<PathBuf> {
    let (first, rest) = rel.split_once(['/', '\\']).unwrap_or((rel, ""));
    if first == "Documents" {
        Some(join_rel(dirs.documents.as_ref()?, rest))
    } else {
        Some(join_rel(dirs.home.as_ref()?, rel))
    }
}

/// The Steam installs to search for games, most likely first.
/// `registry` are the Steam folders the Windows registry names
/// ([`registry_steam_paths`]), empty elsewhere.
pub fn steam_roots(os: Os, dirs: &UserDirs, env: Env, registry: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    match os {
        Os::Linux => {
            if let Some(h) = &dirs.home {
                for rel in [
                    ".local/share/Steam",
                    ".steam/steam",
                    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                    "snap/steam/common/.local/share/Steam",
                ] {
                    roots.push(join_rel(h, rel));
                }
            }
        }
        Os::MacOs => {
            if let Some(h) = &dirs.home {
                roots.push(join_rel(h, "Library/Application Support/Steam"));
            }
        }
        Os::Windows => {
            // Built as strings so they are Windows paths on any host. The
            // registry's SteamPath uses forward slashes.
            let mut candidates: Vec<String> = registry
                .iter()
                .map(|p| p.to_string_lossy().replace('/', "\\"))
                .collect();
            for var in ["ProgramFiles(x86)", "ProgramFiles"] {
                if let Some(dir) = env(var).filter(|v| !v.is_empty()) {
                    let dir = dir.to_string_lossy().into_owned();
                    candidates.push(format!("{}\\Steam", dir.trim_end_matches('\\')));
                }
            }
            candidates.push(r"C:\Program Files (x86)\Steam".to_owned());
            candidates.push(r"C:\Program Files\Steam".to_owned());
            // Windows paths are case-insensitive.
            let mut seen = Vec::new();
            for c in candidates {
                let c = c.trim_end_matches('\\');
                let key = c.to_lowercase();
                if !seen.contains(&key) {
                    seen.push(key);
                    roots.push(PathBuf::from(c));
                }
            }
        }
    }
    roots
}

/// [`steam_roots`] on this system.
pub fn current_steam_roots() -> Vec<PathBuf> {
    steam_roots(
        Os::current(),
        &UserDirs::current(),
        &|k| std::env::var_os(k),
        &registry_steam_paths(),
    )
}

/// Steam folders recorded in the Windows registry (`SteamPath` of the
/// current user, `InstallPath` of the machine). Empty on other systems.
pub fn registry_steam_paths() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        windows_registry_steam_paths()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
fn windows_registry_steam_paths() -> Vec<PathBuf> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    let read = |key: &windows_registry::Key, path: &str, value: &str| {
        key.open(path)
            .and_then(|k| k.get_string(value))
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    };
    [
        read(CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        read(
            LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
        read(LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A program to run, with its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// Ways to start the Steam game `app_id` on `os`, to be tried in order until
/// one starts.
pub fn launch_commands(os: Os, app_id: u64) -> Vec<LaunchCommand> {
    let cmd = |program: &str, args: Vec<String>| LaunchCommand {
        program: program.to_owned(),
        args,
    };
    let url = format!("steam://rungameid/{app_id}");
    match os {
        // `steam` is on PATH for native installs; the URL also reaches
        // Flatpak and Snap installs through the desktop's URL handler.
        Os::Linux => vec![
            cmd("steam", vec!["-applaunch".into(), app_id.to_string()]),
            cmd("xdg-open", vec![url]),
        ],
        // `start` is a cmd built-in that opens the URL with Steam; its
        // first quoted argument is a window title, hence the empty one.
        Os::Windows => vec![cmd(
            "cmd",
            vec!["/C".into(), "start".into(), String::new(), url],
        )],
        Os::MacOs => vec![cmd("open", vec![url])],
    }
}

/// Starts the Steam game `app_id` (through Steam, so the Paradox launcher
/// and Steam overlay behave as usual). Returns once a command started; does
/// not wait for the game.
pub fn launch_game(app_id: u64) -> std::io::Result<()> {
    let mut last = None;
    for cmd in launch_commands(Os::current(), app_id) {
        match spawn_detached(&cmd) {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no way to start Steam on this system")))
}

fn spawn_detached(cmd: &LaunchCommand) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut command = Command::new(&cmd.program);
    command
        .args(&cmd.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashes up for `cmd`.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn()?;
    // Reap the child when it exits (it is short-lived when Steam runs).
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// `path` with its components joined onto `base` one by one, so the result
/// uses the OS's separator.
fn join_rel(base: &Path, rel: &str) -> PathBuf {
    rel.split(['/', '\\'])
        .filter(|c| !c.is_empty())
        .fold(base.to_owned(), |p, c| p.join(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v)))
            .collect();
        move |k| map.get(k).cloned()
    }

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    const GAME_MODS: &str = "Documents/Paradox Interactive/Some Game/mod";

    #[test]
    fn windows_documents_follow_onedrive() {
        let known = KnownFolders {
            profile: Some(p(r"C:\Users\x")),
            documents: Some(p(r"C:\Users\x\OneDrive\Documents")),
            local_app_data: Some(p(r"C:\Users\x\AppData\Local")),
        };
        let dirs = UserDirs::resolve(Os::Windows, &env(&[]), &known);
        assert_eq!(dirs.documents, Some(p(r"C:\Users\x\OneDrive\Documents")));
        let mods = resolve_user_path(GAME_MODS, &dirs).unwrap();
        assert!(mods.starts_with(r"C:\Users\x\OneDrive\Documents"));
        assert!(mods.ends_with("Paradox Interactive/Some Game/mod"));
    }

    #[test]
    fn windows_ignores_msys_home() {
        // Git Bash / MSYS set HOME=/c/Users/x, which is not a Windows path.
        let e = env(&[("HOME", "/c/Users/x"), ("USERPROFILE", r"C:\Users\x")]);
        let dirs = UserDirs::resolve(Os::Windows, &e, &KnownFolders::default());
        assert_eq!(dirs.home, Some(p(r"C:\Users\x")));
        // Without a known Documents folder: <home>\Documents.
        assert_eq!(dirs.documents, Some(p(r"C:\Users\x").join("Documents")));
    }

    #[test]
    fn windows_home_falls_back_to_known_profile() {
        let known = KnownFolders {
            profile: Some(p(r"C:\Users\y")),
            ..KnownFolders::default()
        };
        let dirs = UserDirs::resolve(Os::Windows, &env(&[]), &known);
        assert_eq!(dirs.home, Some(p(r"C:\Users\y")));
    }

    #[test]
    fn macos_mod_dir_under_documents() {
        let e = env(&[("HOME", "/Users/x")]);
        let dirs = UserDirs::resolve(Os::MacOs, &e, &KnownFolders::default());
        assert_eq!(
            resolve_user_path(GAME_MODS, &dirs),
            Some(p("/Users/x/Documents/Paradox Interactive/Some Game/mod"))
        );
    }

    #[test]
    fn linux_mod_dir_under_home() {
        let e = env(&[("HOME", "/home/x")]);
        let dirs = UserDirs::resolve(Os::Linux, &e, &KnownFolders::default());
        assert_eq!(
            resolve_user_path(".local/share/Paradox Interactive/Some Game/mod", &dirs),
            Some(p("/home/x/.local/share/Paradox Interactive/Some Game/mod"))
        );
    }

    #[test]
    fn unix_home_falls_back_to_known_profile_when_home_unset_or_relative() {
        let known = KnownFolders {
            profile: Some(p("/home/pw")),
            ..KnownFolders::default()
        };
        for e in [env(&[]), env(&[("HOME", "")]), env(&[("HOME", "rel")])] {
            let dirs = UserDirs::resolve(Os::Linux, &e, &known);
            assert_eq!(dirs.home, Some(p("/home/pw")));
        }
    }

    #[test]
    fn no_home_no_path() {
        let dirs = UserDirs::resolve(Os::Linux, &env(&[]), &KnownFolders::default());
        assert_eq!(dirs, UserDirs::default());
        assert_eq!(resolve_user_path(GAME_MODS, &dirs), None);
    }

    #[test]
    fn cache_dir_per_os() {
        let linux = |pairs: &[(&str, &str)]| {
            UserDirs::resolve(Os::Linux, &env(pairs), &KnownFolders::default()).cache
        };
        assert_eq!(linux(&[("HOME", "/home/x")]), Some(p("/home/x/.cache")));
        assert_eq!(
            linux(&[("HOME", "/home/x"), ("XDG_CACHE_HOME", "/c")]),
            Some(p("/c"))
        );
        // A relative XDG_CACHE_HOME is invalid and ignored.
        assert_eq!(
            linux(&[("HOME", "/home/x"), ("XDG_CACHE_HOME", "c")]),
            Some(p("/home/x/.cache"))
        );
        let mac = UserDirs::resolve(
            Os::MacOs,
            &env(&[("HOME", "/Users/x")]),
            &KnownFolders::default(),
        );
        assert_eq!(mac.cache, Some(p("/Users/x/Library/Caches")));
        let known = KnownFolders {
            local_app_data: Some(p(r"C:\Users\x\AppData\Local")),
            ..KnownFolders::default()
        };
        let win =
            |pairs: &[(&str, &str)]| UserDirs::resolve(Os::Windows, &env(pairs), &known).cache;
        assert_eq!(win(&[]), Some(p(r"C:\Users\x\AppData\Local")));
        assert_eq!(win(&[("LOCALAPPDATA", r"D:\Local")]), Some(p(r"D:\Local")));
    }

    #[test]
    fn windows_registry_steam_path_first() {
        let e = env(&[
            ("ProgramFiles(x86)", r"C:\Program Files (x86)"),
            ("ProgramFiles", r"C:\Program Files"),
        ]);
        let roots = steam_roots(
            Os::Windows,
            &UserDirs::default(),
            &e,
            // SteamPath is stored with forward slashes and in lower case.
            &[p("d:/games/steam"), p("c:/program files (x86)/steam")],
        );
        assert_eq!(
            roots,
            vec![
                p(r"d:\games\steam"),
                p(r"c:\program files (x86)\steam"),
                p(r"C:\Program Files\Steam"),
            ]
        );
    }

    #[test]
    fn windows_steam_roots_without_registry_or_env() {
        let roots = steam_roots(Os::Windows, &UserDirs::default(), &env(&[]), &[]);
        assert_eq!(
            roots,
            vec![
                p(r"C:\Program Files (x86)\Steam"),
                p(r"C:\Program Files\Steam")
            ]
        );
    }

    #[test]
    fn macos_steam_root() {
        let dirs = UserDirs::resolve(
            Os::MacOs,
            &env(&[("HOME", "/Users/x")]),
            &KnownFolders::default(),
        );
        assert_eq!(
            steam_roots(Os::MacOs, &dirs, &env(&[]), &[]),
            vec![p("/Users/x/Library/Application Support/Steam")]
        );
    }

    #[test]
    fn linux_steam_roots() {
        let dirs = UserDirs::resolve(
            Os::Linux,
            &env(&[("HOME", "/home/x")]),
            &KnownFolders::default(),
        );
        assert_eq!(
            steam_roots(Os::Linux, &dirs, &env(&[]), &[]),
            vec![
                p("/home/x/.local/share/Steam"),
                p("/home/x/.steam/steam"),
                p("/home/x/.var/app/com.valvesoftware.Steam/.local/share/Steam"),
                p("/home/x/snap/steam/common/.local/share/Steam"),
            ]
        );
    }

    #[test]
    fn launch_commands_per_os() {
        let cmd = |program: &str, args: &[&str]| LaunchCommand {
            program: program.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
        };
        assert_eq!(
            launch_commands(Os::Linux, 12345),
            vec![
                cmd("steam", &["-applaunch", "12345"]),
                cmd("xdg-open", &["steam://rungameid/12345"]),
            ]
        );
        assert_eq!(
            launch_commands(Os::Windows, 12345),
            vec![cmd("cmd", &["/C", "start", "", "steam://rungameid/12345"])]
        );
        assert_eq!(
            launch_commands(Os::MacOs, 12345),
            vec![cmd("open", &["steam://rungameid/12345"])]
        );
    }
}
