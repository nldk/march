//! Long-running work off the UI thread: Build, ▶ Play (build → install →
//! start the game), Preview and reading the game's error log. The same
//! march-build session code as the CLI; game launching and opening files go
//! through an injected [`Launcher`] so tests never start anything.

use march_build::BuildError;
use march_build::build::{BuildMode, has_errors};
use march_build::compiler::Compiler;
use march_build::install::{InstallOptions, foreign_paths};
use march_build::session::{Options, PackRegistration, Session};
use march_build::source::{Origin, SourceDb};
use march_build::variant::VariantSpec;
use march_diagnostics::{Diagnostic, Severity};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobKind {
    /// Check without writing (the Console's full check).
    Check,
    Build,
    /// Build, install, start the game. `force`: replace a mod folder of the
    /// same id that MARCH did not install (the user agreed).
    Play {
        force: bool,
    },
    /// Render the trees to `target/preview.html` and open it.
    Preview,
    /// Translate the game's error log to source locations.
    ReadLog,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRequest {
    pub kind: JobKind,
    pub project: PathBuf,
    pub variant: VariantSpec,
    pub game_dir: Option<PathBuf>,
    /// Mod folder override (Settings); the pack's default otherwise.
    pub mod_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Where a group of diagnostics came from (the Console keeps one list each).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagSource {
    /// The Studio's own check while editing.
    Live,
    Build,
    GameLog,
}

/// A diagnostic ready for the Console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleDiag {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    /// Project-relative `.march`/`mod.toml` path; `None` for library or
    /// pack sources (shown in `location`).
    pub file: Option<PathBuf>,
    /// `path:line:col` as shown.
    pub location: String,
    pub line: u32,
    pub col: u32,
    /// Byte offset in the file (for go-to).
    pub offset: u32,
    pub help: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobEvent {
    Line(LineKind, String),
    Diagnostics(DiagSource, Vec<ConsoleDiag>),
    /// Play stopped: installing would replace these (not installed by
    /// MARCH). Ask, then rerun with `force`.
    NeedsForce(Vec<PathBuf>),
    /// The game was started (Play).
    Launched,
    Done {
        ok: bool,
        summary: String,
    },
}

/// Starts the game and opens files; injected so tests record instead.
pub trait Launcher: Send + Sync {
    /// Starts the game through Steam (`app_id` from the pack).
    fn launch(&self, app_id: Option<u64>) -> Result<(), String>;
    /// Opens a file with the system's default program.
    fn open(&self, path: &Path) -> Result<(), String>;
}

/// The real launcher: the game through Steam
/// (`march_gamepack::platform::launch_game`), files with the system's
/// default program.
pub struct SystemLauncher;

fn spawn(program: &str, args: &[&str]) -> Result<(), String> {
    std::process::Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not run `{program}`: {e}"))
}

fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return spawn("cmd", &["/C", "start", "", url]);
    #[cfg(target_os = "macos")]
    return spawn("open", &[url]);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    return spawn("xdg-open", &[url]);
}

impl Launcher for SystemLauncher {
    fn launch(&self, app_id: Option<u64>) -> Result<(), String> {
        let id = app_id.ok_or("the game pack has no Steam app id; start the game yourself")?;
        march_gamepack::platform::launch_game(id).map_err(|e| format!("could not start Steam: {e}"))
    }
    fn open(&self, path: &Path) -> Result<(), String> {
        open_url(&path.to_string_lossy())
    }
}

/// What jobs run with: the pack registrations, the compile stage and the
/// launcher.
#[derive(Clone)]
pub struct Toolchain {
    pub packs: &'static [PackRegistration],
    pub compiler: fn(&Session) -> Box<dyn Compiler>,
    pub launcher: Arc<dyn Launcher>,
}

/// The real compiler (same as `march build`).
pub fn driver_compiler(session: &Session) -> Box<dyn Compiler> {
    Box::new(march_driver::Driver {
        game: march_driver::GameSource::Install(session.game_install.clone()),
    })
}

/// Converts diagnostics for the Console.
pub fn console_diags(diags: &[Diagnostic], sources: &SourceDb) -> Vec<ConsoleDiag> {
    diags
        .iter()
        .map(|d| {
            let span = d.primary.span;
            let file = sources.get(span.file);
            let (line, col) = file.map_or((0, 0), |f| f.lines.line_col(span.start));
            // Go-to opens the project's own `.march` files; others (mod.toml,
            // images, libraries) are only named.
            let rel = file
                .filter(|f| f.origin == Origin::Own && f.display.ends_with(".march"))
                .map(|f| PathBuf::from(&f.display));
            let location = match file {
                None => String::new(),
                Some(f) if f.text.is_empty() && line <= 1 => f.display.clone(),
                Some(f) => format!("{}:{line}:{col}", f.display),
            };
            ConsoleDiag {
                severity: d.severity,
                code: d.code.to_owned(),
                message: d.message.clone(),
                location,
                file: rel,
                line,
                col,
                offset: span.start,
                help: d.help.clone(),
            }
        })
        .collect()
}

struct Run<'a> {
    emit: &'a mut dyn FnMut(JobEvent),
}

impl Run<'_> {
    fn line(&mut self, kind: LineKind, text: impl Into<String>) {
        (self.emit)(JobEvent::Line(kind, text.into()));
    }
    fn fail(&mut self, summary: impl Into<String>) {
        let summary = summary.into();
        self.line(LineKind::Error, summary.clone());
        (self.emit)(JobEvent::Done { ok: false, summary });
    }
    fn done(&mut self, summary: impl Into<String>) {
        let summary = summary.into();
        self.line(LineKind::Success, summary.clone());
        (self.emit)(JobEvent::Done { ok: true, summary });
    }
    /// Reports a failure that stops the job.
    fn error(&mut self, e: BuildError, source: DiagSource) {
        match e {
            BuildError::Diagnostics {
                sources,
                diagnostics,
            } => {
                let n = diagnostics.len();
                (self.emit)(JobEvent::Diagnostics(
                    source,
                    console_diags(&diagnostics, &sources),
                ));
                self.fail(format!("The project has errors ({n})."));
            }
            other => self.fail(other.to_string()),
        }
    }
}

/// Runs one job to completion, reporting through `emit`. Always ends with
/// [`JobEvent::Done`] or [`JobEvent::NeedsForce`].
pub fn run_job(req: &JobRequest, tc: &Toolchain, emit: &mut dyn FnMut(JobEvent)) {
    let mut run = Run { emit };
    let opts = Options {
        project_dir: req.project.clone(),
        variant: req.variant.clone(),
        debug: false,
        cache_dir: None,
        game_dir: req.game_dir.clone(),
    };
    let session = match Session::open(&opts, tc.packs) {
        Ok(s) => s,
        Err(e) => return run.error(e, DiagSource::Build),
    };
    for note in &session.notes {
        run.line(LineKind::Info, format!("note: {note}"));
    }
    let variant = session.variant.name.clone();
    match &req.kind {
        JobKind::ReadLog => return read_log(&session, &mut run),
        JobKind::Preview => return preview(&session, tc, &mut run),
        _ => {}
    }
    let mode = match req.kind {
        JobKind::Check => BuildMode::Check,
        _ => BuildMode::Write,
    };
    run.line(
        LineKind::Info,
        match mode {
            BuildMode::Check => format!("Checking `{variant}`…"),
            BuildMode::Write => format!("Building `{variant}`…"),
        },
    );
    let compiler = (tc.compiler)(&session);
    let report = match session.build(&*compiler, mode) {
        Ok(r) => r,
        Err(e) => return run.error(e, DiagSource::Build),
    };
    (run.emit)(JobEvent::Diagnostics(
        DiagSource::Build,
        console_diags(&report.diagnostics, &session.project.sources),
    ));
    if report.has_errors() {
        let n = report
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        let s = if n == 1 { "" } else { "s" };
        return run.fail(format!("Build failed: {n} error{s}."));
    }
    let force = match req.kind {
        JobKind::Check => return run.done("No errors."),
        JobKind::Build => {
            return run.done(format!(
                "Built `{variant}` into {}",
                report.mod_dir.display()
            ));
        }
        JobKind::Play { force } => force,
        _ => unreachable!(),
    };
    run.line(
        LineKind::Info,
        format!("Built `{variant}` into {}", report.mod_dir.display()),
    );

    let mod_dir = match session.mod_dir(req.mod_dir.as_deref()) {
        Ok(d) => d,
        Err(_) => {
            return run.fail(
                "The game's mod folder is not known on this system: set it in Settings (Mod folder).",
            );
        }
    };
    let id = &session.project.manifest.r#mod.id;
    let foreign = foreign_paths(&mod_dir, id);
    if !foreign.is_empty() && !force {
        run.line(
            LineKind::Warning,
            format!(
                "{} was not installed by MARCH; not replacing it without asking.",
                foreign
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(" and ")
            ),
        );
        (run.emit)(JobEvent::NeedsForce(foreign));
        return;
    }
    let installed = match session.install(&report, Some(&mod_dir), &InstallOptions { force }) {
        Ok(i) => i,
        Err(e) => return run.error(e, DiagSource::Build),
    };
    run.line(
        LineKind::Info,
        format!("Installed into {}", installed.folder.display()),
    );
    run.line(
        LineKind::Info,
        "Enable the mod in the game's launcher once (the Studio does not change playsets).",
    );
    match tc.launcher.launch(session.pack.steam_app_id()) {
        Ok(()) => {
            (run.emit)(JobEvent::Launched);
            run.done("Started the game through Steam.");
        }
        Err(e) => run.fail(format!("Installed, but could not start the game: {e}")),
    }
}

fn read_log(session: &Session, run: &mut Run<'_>) {
    let Some(log) = session.error_log_path() else {
        return run.fail("The game's error log location is not known for this game.");
    };
    if !log.is_file() {
        return run.done(format!("No game log yet ({}).", log.display()));
    }
    match session.translate_log(&log) {
        Ok(diags) => {
            let n = diags.len();
            (run.emit)(JobEvent::Diagnostics(
                DiagSource::GameLog,
                console_diags(&diags, &session.project.sources),
            ));
            run.done(match n {
                0 => "Game log: no entries about this mod.".to_owned(),
                1 => "Game log: 1 entry about this mod.".to_owned(),
                n => format!("Game log: {n} entries about this mod."),
            });
        }
        Err(e) => run.error(e, DiagSource::GameLog),
    }
}

fn preview(session: &Session, tc: &Toolchain, run: &mut Run<'_>) {
    run.line(LineKind::Info, "Checking for the preview…");
    let program = march_driver::program::checked_program(session);
    (run.emit)(JobEvent::Diagnostics(
        DiagSource::Build,
        console_diags(&program.diagnostics, &session.project.sources),
    ));
    if has_errors(&program.diagnostics) {
        return run.fail("Preview needs a project without errors.");
    }
    let trees = match march_gamepack::previews(&*session.pack, &program.decls, &program.loc) {
        Ok(t) => t,
        Err(diags) => {
            (run.emit)(JobEvent::Diagnostics(
                DiagSource::Build,
                console_diags(&diags, &session.project.sources),
            ));
            return run.fail("The preview could not be drawn.");
        }
    };
    if trees.is_empty() {
        return run.fail("Nothing to preview yet (no focus tree).");
    }
    let path = session.project.root.join("target").join("preview.html");
    let written = std::fs::create_dir_all(path.parent().expect("has parent"))
        .and_then(|()| std::fs::write(&path, march_preview::render_html(&trees)));
    if let Err(e) = written {
        return run.fail(format!("Cannot write {}: {e}", path.display()));
    }
    let _ = tc.launcher.open(&path);
    run.done(format!("Preview written to {}", path.display()));
}

/// Runs `req` on a worker thread; events arrive on the receiver.
pub fn spawn_job(req: JobRequest, tc: Toolchain) -> Receiver<JobEvent> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("march-studio-job".to_owned())
        .spawn(move || {
            let mut emit = |e: JobEvent| {
                let _ = tx.send(e);
            };
            run_job(&req, &tc, &mut emit);
        })
        .expect("spawn job thread");
    rx
}
