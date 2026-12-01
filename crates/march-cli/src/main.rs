mod embedded;
mod packs;
mod tools;

use clap::{Args, Parser, Subcommand};
use march_build::BuildError;
use march_build::build::{BuildMode, BuildReport};
use march_build::install::InstallOptions;
use march_build::loc::LocOutcome;
use march_build::new::{NewOptions, default_game_version, new_project};
use march_build::pack::sync as sync_pack;
use march_build::project::{LoadOptions, Project, find_root};
use march_build::render::render_all;
use march_build::session::{Options, PackRegistration, Session};
use march_build::source::SourceDb;
use march_build::tools::run_fmt;
use march_build::variant::VariantSpec;
use march_build::watch::watch;
use march_diagnostics::Diagnostic;
use march_pdx::LocFile;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

/// MARCH Assembles Readable Clausewitz Hacks.
#[derive(Parser)]
#[command(name = "march", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a new mod project folder
    New {
        /// Folder to create; its name becomes the mod's display name
        path: PathBuf,
        /// Mod id (default: derived from the folder name)
        #[arg(long)]
        id: Option<String>,
        /// Game pack (default: the first one compiled in)
        #[arg(long)]
        game: Option<String>,
        /// Game install folder, for the default game_version (default: detected)
        #[arg(long, value_name = "DIR", env = "MARCH_GAME_DIR")]
        game_dir: Option<PathBuf>,
    },
    /// Compile the mod into target/<variant>/
    Build(BuildArgs),
    /// Check the mod without writing anything
    Check {
        #[command(flatten)]
        build: BuildArgs,
        /// Instead: compare the last build with other installed mods, the
        /// [mods] dependencies and the base game (same files, IDs, keys)
        #[arg(long)]
        conflicts: bool,
        /// Mod folder with the other mods (default: the game's user mod folder)
        #[arg(long, value_name = "DIR", requires = "conflicts")]
        mod_dir: Option<PathBuf>,
    },
    /// Show the game's error.log entries about this mod at their .march source
    Log {
        #[command(flatten)]
        build: BuildArgs,
        /// The log to read (default: the game's error.log)
        #[arg(long, value_name = "FILE")]
        log: Option<PathBuf>,
    },
    /// Build, then copy the mod into the game's mod folder
    Install {
        #[command(flatten)]
        build: BuildArgs,
        /// Mod folder to install into (default: the game's user mod folder)
        #[arg(long, value_name = "DIR")]
        mod_dir: Option<PathBuf>,
        /// Replace a mod folder or .mod file of the same ID that MARCH did
        /// not install (its contents are deleted)
        #[arg(long)]
        force: bool,
    },
    /// Build with the tests (debug), install, and print the console command
    /// that runs them in game
    Test {
        #[command(flatten)]
        build: BuildArgs,
        /// Mod folder to install into (default: the game's user mod folder)
        #[arg(long, value_name = "DIR", conflicts_with = "results")]
        mod_dir: Option<PathBuf>,
        /// Replace a mod folder or .mod file of the same ID that MARCH did
        /// not install (its contents are deleted)
        #[arg(long, conflicts_with = "results")]
        force: bool,
        /// Instead: report the latest test run from the game's log
        #[arg(long)]
        results: bool,
        /// The log to read (default: the game's game.log)
        #[arg(long, value_name = "FILE", requires = "results")]
        log: Option<PathBuf>,
    },
    /// Rebuild and reinstall whenever sources, assets or mod.toml change
    Watch {
        #[command(flatten)]
        build: BuildArgs,
        /// Mod folder to install into (default: the game's user mod folder)
        #[arg(long, value_name = "DIR")]
        mod_dir: Option<PathBuf>,
        /// Only rebuild, do not install
        #[arg(long)]
        no_install: bool,
        /// Replace a mod folder or .mod file of the same ID that MARCH did
        /// not install (its contents are deleted)
        #[arg(long, conflicts_with = "no_install")]
        force: bool,
    },
    /// Format the project's .march files
    Fmt {
        /// Report files that would change, write nothing
        #[arg(long)]
        check: bool,
        /// Project folder (default: the current folder or a parent with mod.toml)
        #[arg(short = 'C', long = "project", value_name = "DIR")]
        project: Option<PathBuf>,
    },
    /// Render the mod's trees (e.g. focus trees) to one HTML page
    Preview {
        #[command(flatten)]
        build: BuildArgs,
        /// Page to write (default: target/preview.html in the project)
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Run the language server on stdin/stdout
    Lsp {
        /// Talk over stdin/stdout (the default and only transport; accepted
        /// because editors such as VS Code pass it)
        #[arg(long)]
        stdio: bool,
    },
    /// Open MARCH Studio, the visual editor (installed next to `march`)
    Studio {
        /// Project folder to open (default: the Studio's welcome screen)
        dir: Option<PathBuf>,
    },
    /// Game pack data
    Pack {
        #[command(subcommand)]
        command: PackCmd,
    },
    /// Translations: loc/translations.csv
    Loc {
        #[command(subcommand)]
        command: LocCmd,
    },
}

#[derive(Subcommand)]
enum LocCmd {
    /// Refresh loc/translations.csv from the mod's text (to send to translators)
    Export {
        #[command(flatten)]
        build: BuildArgs,
        /// Write the table here instead of loc/translations.csv
        #[arg(short = 'o', long, value_name = "FILE")]
        out: Option<PathBuf>,
        /// Take the default-language text from this localisation file
        /// instead of compiling the mod
        #[arg(long, value_name = "FILE")]
        source: Option<PathBuf>,
    },
    /// Merge a translated CSV into loc/translations.csv
    Import {
        /// The CSV returned by a translator
        file: PathBuf,
        /// Project folder (default: the current folder or a parent with mod.toml)
        #[arg(short = 'C', long = "project", value_name = "DIR")]
        project: Option<PathBuf>,
    },
    /// Report missing and outdated translations per language
    Report {
        #[command(flatten)]
        build: BuildArgs,
        /// Take the default-language text from this localisation file
        /// instead of compiling the mod
        #[arg(long, value_name = "FILE")]
        source: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum PackCmd {
    /// Generate the pack's data from the installed game into the user cache
    Sync {
        /// Game pack (default: the project's game, else the first one compiled in)
        #[arg(long)]
        game: Option<String>,
        /// Game install folder (default: detected)
        #[arg(long, value_name = "DIR", env = "MARCH_GAME_DIR")]
        game_dir: Option<PathBuf>,
    },
}

#[derive(Args, Clone)]
struct BuildArgs {
    /// Project folder (default: the current folder or a parent with mod.toml)
    #[arg(short = 'C', long = "project", value_name = "DIR")]
    project: Option<PathBuf>,
    /// Build a variant from [variants] in mod.toml
    #[arg(long, conflicts_with = "with")]
    variant: Option<String>,
    /// Build against a [mods] entry (repeatable); an ad-hoc variant
    #[arg(long = "with", value_name = "MOD")]
    with: Vec<String>,
    /// Include @debugOnly and @if(debug) code
    #[arg(long)]
    debug: bool,
    /// Game install folder (default: detected)
    #[arg(long, value_name = "DIR", env = "MARCH_GAME_DIR")]
    game_dir: Option<PathBuf>,
}

impl BuildArgs {
    fn options(&self) -> Options {
        let variant = match (&self.variant, self.with.is_empty()) {
            (Some(v), _) => VariantSpec::Named(v.clone()),
            (None, false) => VariantSpec::With(self.with.clone()),
            (None, true) => VariantSpec::Default,
        };
        Options {
            project_dir: self.project.clone().unwrap_or_else(|| PathBuf::from(".")),
            variant,
            debug: self.debug,
            cache_dir: None,
            game_dir: self.game_dir.clone(),
        }
    }
}

fn color() -> bool {
    std::io::stderr().is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
        // Windows: switch the console to ANSI escapes; a console that
        // cannot (before Windows 10) gets plain text. Elsewhere `None`.
        && anstyle_query::windows::enable_ansi_colors().unwrap_or(true)
}

fn print_diagnostics(diags: &[Diagnostic], sources: &SourceDb) {
    if !diags.is_empty() {
        eprint!("{}", render_all(diags, sources, color()));
    }
}

/// Command failed; the reason was already printed.
struct Failed;

fn report_error(e: BuildError) -> Failed {
    match e {
        BuildError::Diagnostics {
            sources,
            diagnostics,
        } => print_diagnostics(&diagnostics, &sources),
        other => eprintln!("error: {other}"),
    }
    Failed
}

fn not_available(what: &str) -> Failed {
    eprintln!("error: `march {what}` is not available yet in this build of `march`");
    Failed
}

fn packs() -> &'static [PackRegistration] {
    packs::packs()
}

/// The registration for `game`, or the first one; prints an error if unknown.
fn registration(game: Option<&str>) -> Result<&'static PackRegistration, Failed> {
    let found = match game {
        Some(g) => packs().iter().find(|p| p.id == g),
        None => packs().first(),
    };
    found.ok_or_else(|| {
        let known: Vec<&str> = packs().iter().map(|p| p.id).collect();
        eprintln!(
            "error: no game pack `{}`; available: {}",
            game.unwrap_or_default(),
            known.join(", ")
        );
        Failed
    })
}

/// Opens the session for a build command and prints its notes.
fn open_session(args: &BuildArgs) -> Result<Session<'static>, Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    for note in &session.notes {
        eprintln!("note: {note}");
    }
    Ok(session)
}

/// Builds (and prints diagnostics); `Err` when there were errors.
fn build(session: &Session, mode: BuildMode) -> Result<BuildReport, Failed> {
    let compiler = tools::compiler(session);
    let report = session.build(&*compiler, mode).map_err(report_error)?;
    print_diagnostics(&report.diagnostics, &session.project.sources);
    if report.has_errors() {
        Err(Failed)
    } else {
        Ok(report)
    }
}

fn cmd_new(
    path: &Path,
    id: Option<String>,
    game: Option<&str>,
    game_dir: Option<&Path>,
) -> Result<(), Failed> {
    let registration = registration(game)?;
    new_project(&NewOptions {
        path: path.to_owned(),
        id,
        game: registration.id.to_owned(),
        game_version: default_game_version(registration, game_dir),
        main_template: registration.main_template.to_owned(),
    })
    .map_err(report_error)?;
    println!("Created {}", path.display());
    Ok(())
}

fn cmd_build(args: &BuildArgs, mode: BuildMode) -> Result<(), Failed> {
    let session = open_session(args)?;
    let report = build(&session, mode)?;
    match mode {
        BuildMode::Write => println!(
            "Built `{}` → {}",
            session.variant.name,
            report.mod_dir.display()
        ),
        BuildMode::Check => println!("No errors."),
    }
    Ok(())
}

fn cmd_conflicts(args: &BuildArgs, mod_dir: Option<&Path>) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    let diags = session.conflicts(mod_dir).map_err(report_error)?;
    print_diagnostics(&diags, &session.project.sources);
    if diags.is_empty() {
        println!("No conflicts found.");
    }
    Ok(())
}

fn cmd_log(args: &BuildArgs, log: Option<&Path>) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    let Some(log) = log.map(Path::to_owned).or_else(|| session.error_log_path()) else {
        eprintln!("error: the game's error.log location is not known; pass --log <file>");
        return Err(Failed);
    };
    let diags = session.translate_log(&log).map_err(report_error)?;
    print_diagnostics(&diags, &session.project.sources);
    match diags.len() {
        0 => println!("No entries in {} are about this mod.", log.display()),
        1 => println!("1 entry in {} is about this mod.", log.display()),
        n => println!("{n} entries in {} are about this mod.", log.display()),
    }
    Ok(())
}

fn cmd_install(args: &BuildArgs, mod_dir: Option<&Path>, force: bool) -> Result<(), Failed> {
    let session = open_session(args)?;
    let report = build(&session, BuildMode::Write)?;
    let installed = session
        .install(&report, mod_dir, &InstallOptions { force })
        .map_err(report_error)?;
    println!("Installed into {}", installed.folder.display());
    Ok(())
}

/// `march test`: the debug build (tests included), installed.
fn cmd_test(args: &BuildArgs, mod_dir: Option<&Path>, force: bool) -> Result<(), Failed> {
    let args = BuildArgs {
        debug: true,
        ..args.clone()
    };
    let session = open_session(&args)?;
    let report = build(&session, BuildMode::Write)?;
    let installed = session
        .install(&report, mod_dir, &InstallOptions { force })
        .map_err(report_error)?;
    println!("Installed into {}", installed.folder.display());
    match session.test_index() {
        Ok(index) if !index.tests.is_empty() => {
            println!(
                "{} tests. Start the game with this mod, load a game, open the console and run:",
                index.tests.len()
            );
            println!("    {}", index.command);
            println!("Then: march test --results");
        }
        _ => println!("The mod has no tests."),
    }
    Ok(())
}

/// `march test --results`: the latest run in the game's log.
fn cmd_test_results(args: &BuildArgs, log: Option<&Path>) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    let Some(log) = log.map(Path::to_owned).or_else(|| session.test_log_path()) else {
        eprintln!("error: the game's log location is not known; pass --log <file>");
        return Err(Failed);
    };
    let index = session.test_index().map_err(report_error)?;
    let report = session.test_report(&log).map_err(report_error)?;
    print!("{}", report.render());
    if report.run.is_none() {
        println!(
            "Read {}. Install with `march test`, then run `{}` in the game console.",
            log.display(),
            index.command
        );
    }
    if report.ok() { Ok(()) } else { Err(Failed) }
}

/// One watch cycle: reload the project (mod.toml may have changed), build,
/// install, print how to reload in game.
fn watch_cycle(
    args: &BuildArgs,
    mod_dir: Option<&Path>,
    install: bool,
    force: bool,
) -> Result<(), Failed> {
    let session = open_session(args)?;
    let report = build(&session, BuildMode::Write)?;
    if install {
        let installed = session
            .install(&report, mod_dir, &InstallOptions { force })
            .map_err(report_error)?;
        println!("Installed into {}", installed.folder.display());
    } else {
        println!("Built → {}", report.mod_dir.display());
    }
    for line in (session.registration.reload_hint)(&report.changed) {
        println!("{line}");
    }
    Ok(())
}

fn cmd_watch(
    args: &BuildArgs,
    mod_dir: Option<&Path>,
    no_install: bool,
    force: bool,
) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    let root = session.project.root.clone();
    let libs = session.path_library_roots();
    drop(session);
    let _ = watch_cycle(args, mod_dir, !no_install, force);
    println!("Watching {} for changes (Ctrl-C to stop)…", root.display());
    watch(&root, &libs, Duration::from_millis(300), |_| {
        let _ = watch_cycle(args, mod_dir, !no_install, force);
        true
    })
    .map_err(report_error)
}

fn cmd_fmt(check: bool, project: Option<&Path>) -> Result<(), Failed> {
    let Some(formatter) = tools::formatter() else {
        return Err(not_available("fmt"));
    };
    let root = find_root(project.unwrap_or(Path::new("."))).map_err(report_error)?;
    let (project, _) = Project::load(&root, &LoadOptions::default()).map_err(report_error)?;
    let report = run_fmt(&project, &*formatter, check).map_err(report_error)?;
    print_diagnostics(&report.diagnostics, &project.sources);
    for path in &report.changed {
        println!(
            "{} {}",
            if check { "would format" } else { "formatted" },
            path.display()
        );
    }
    if !report.diagnostics.is_empty() || (check && !report.changed.is_empty()) {
        Err(Failed)
    } else {
        Ok(())
    }
}

fn cmd_preview(args: &BuildArgs, out: Option<&Path>) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    let Some(program) = tools::checked_program(&session) else {
        eprintln!("error: `march preview` needs the type checker (coming)");
        return Err(Failed);
    };
    print_diagnostics(&program.diagnostics, &session.project.sources);
    if march_build::build::has_errors(&program.diagnostics) {
        return Err(Failed);
    }
    let trees = march_gamepack::previews(&*session.pack, &program.decls, &program.loc).map_err(
        |diags| {
            print_diagnostics(&diags, &session.project.sources);
            Failed
        },
    )?;
    if trees.is_empty() {
        eprintln!("error: the mod has nothing to preview (no focus tree)");
        return Err(Failed);
    }
    let path = match out {
        Some(p) => p.to_owned(),
        None => session.project.root.join("target").join("preview.html"),
    };
    let written = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, march_preview::render_html(&trees)));
    if let Err(e) = written {
        eprintln!("error: cannot write {}: {e}", path.display());
        return Err(Failed);
    }
    println!("Preview → {}", path.display());
    Ok(())
}

fn cmd_lsp() -> Result<(), Failed> {
    let Some(server) = tools::language_server() else {
        return Err(not_available("lsp"));
    };
    server.run().map_err(|e| {
        eprintln!("error: {e}");
        Failed
    })
}

/// The `march-studio` program: `$MARCH_STUDIO`, else next to this `march`,
/// else on `PATH`. Also returns where it looked, for the error message.
fn find_studio() -> (Option<PathBuf>, Vec<String>) {
    let name = format!("march-studio{}", std::env::consts::EXE_SUFFIX);
    let mut looked = Vec::new();
    if let Some(path) = std::env::var_os("MARCH_STUDIO").filter(|p| !p.is_empty()) {
        let path = PathBuf::from(path);
        looked.push(format!("{} ($MARCH_STUDIO)", path.display()));
        return (path.is_file().then_some(path), looked);
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_owned))
    {
        let path = dir.join(&name);
        looked.push(path.display().to_string());
        if path.is_file() {
            return (Some(path), looked);
        }
    }
    looked.push(format!("`{name}` on PATH"));
    let on_path = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(&name))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.is_file());
    (on_path, looked)
}

/// `march studio [DIR]`: starts the Studio and returns.
fn cmd_studio(dir: Option<&Path>) -> Result<(), Failed> {
    let (program, looked) = find_studio();
    let Some(program) = program else {
        eprintln!(
            "error: MARCH Studio (`march-studio`) is not installed; looked at {}",
            looked.join(", ")
        );
        return Err(Failed);
    };
    let mut cmd = std::process::Command::new(&program);
    if let Some(dir) = dir {
        // The Studio's working folder may differ: pass an absolute path.
        let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
        cmd.arg(dir);
    }
    match cmd.spawn() {
        Ok(_) => {
            println!("Started MARCH Studio");
            Ok(())
        }
        Err(e) => {
            eprintln!("error: cannot start {}: {e}", program.display());
            Err(Failed)
        }
    }
}

fn cmd_pack_sync(game: Option<&str>, game_dir: Option<&Path>) -> Result<(), Failed> {
    // Default: the game of the project we are in, if any.
    let project_game = find_root(Path::new("."))
        .ok()
        .and_then(|root| std::fs::read_to_string(root.join("mod.toml")).ok())
        .and_then(|text| march_project::Manifest::parse(&text).ok())
        .map(|m| m.r#mod.game);
    let registration = registration(game.or(project_game.as_deref()))?;
    let report = sync_pack(registration, game_dir, None).map_err(report_error)?;
    let version = report.version.map(|v| format!(" {v}")).unwrap_or_default();
    println!(
        "Synced `{}` data for the game{version} at {} → {}",
        registration.id,
        report.install.display(),
        report.path.display()
    );
    Ok(())
}

fn load_project(dir: Option<&Path>) -> Result<Project, Failed> {
    let root = find_root(dir.unwrap_or(Path::new("."))).map_err(report_error)?;
    let (project, _) = Project::load(&root, &LoadOptions::default()).map_err(report_error)?;
    Ok(project)
}

/// The project and its default-language text: from `source`, else from
/// compiling (check mode).
fn loc_source(args: &BuildArgs, source: Option<&Path>) -> Result<(Project, LocFile), Failed> {
    if let Some(path) = source {
        let project = load_project(args.project.as_deref())?;
        let loc = march_build::loc::read_source(&project, path).map_err(report_error)?;
        return Ok((project, loc));
    }
    let session = open_session(args)?;
    let report = build(&session, BuildMode::Check)?;
    let Some(loc) = report.loc else {
        eprintln!(
            "error: the compiler provided no localisation; pass --source <file> to use a localisation file"
        );
        return Err(Failed);
    };
    Ok((session.project, loc))
}

fn print_outcome(outcome: &LocOutcome) {
    print_diagnostics(&outcome.diagnostics, &outcome.sources);
}

fn cmd_loc(command: &LocCmd) -> Result<(), Failed> {
    match command {
        LocCmd::Export { build, out, source } => {
            let (project, loc) = loc_source(build, source.as_deref())?;
            let outcome =
                march_build::loc::export(&project, &loc, out.as_deref()).map_err(report_error)?;
            print_outcome(&outcome);
            println!(
                "Wrote {} texts ({}) → {}",
                outcome.table.rows.len(),
                std::iter::once(outcome.table.default_language.as_str())
                    .chain(outcome.table.languages.iter().map(String::as_str))
                    .collect::<Vec<_>>()
                    .join(", "),
                shown(&project, &outcome.path)
            );
        }
        LocCmd::Import { file, project } => {
            let project = load_project(project.as_deref())?;
            let outcome = march_build::loc::import(&project, file).map_err(report_error)?;
            print_outcome(&outcome);
            println!(
                "Merged {} into {}",
                file.display(),
                shown(&project, &outcome.path)
            );
        }
        LocCmd::Report { build, source } => {
            let (project, loc) = loc_source(build, source.as_deref())?;
            let outcome = march_build::loc::report(&project, &loc).map_err(report_error)?;
            print_outcome(&outcome);
            let report = outcome.report.expect("report");
            for lang in &report.languages {
                println!(
                    "{}: {} of {} translated, {} missing, {} outdated",
                    lang.language,
                    lang.translated,
                    lang.total,
                    lang.missing.len(),
                    lang.stale.len()
                );
            }
            if !report.obsolete.is_empty() {
                println!(
                    "{} keys in the table are no longer used",
                    report.obsolete.len()
                );
            }
        }
    }
    Ok(())
}

/// `path` relative to the project root when inside it, forward slashes.
fn shown(project: &Project, path: &Path) -> String {
    path.strip_prefix(&project.root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match &cli.command {
        Cmd::New {
            path,
            id,
            game,
            game_dir,
        } => cmd_new(path, id.clone(), game.as_deref(), game_dir.as_deref()),
        Cmd::Build(args) => cmd_build(args, BuildMode::Write),
        Cmd::Check {
            build,
            conflicts: true,
            mod_dir,
        } => cmd_conflicts(build, mod_dir.as_deref()),
        Cmd::Check { build, .. } => cmd_build(build, BuildMode::Check),
        Cmd::Log { build, log } => cmd_log(build, log.as_deref()),
        Cmd::Install {
            build,
            mod_dir,
            force,
        } => cmd_install(build, mod_dir.as_deref(), *force),
        Cmd::Test {
            build,
            results: true,
            log,
            ..
        } => cmd_test_results(build, log.as_deref()),
        Cmd::Test {
            build,
            mod_dir,
            force,
            ..
        } => cmd_test(build, mod_dir.as_deref(), *force),
        Cmd::Watch {
            build,
            mod_dir,
            no_install,
            force,
        } => cmd_watch(build, mod_dir.as_deref(), *no_install, *force),
        Cmd::Fmt { check, project } => cmd_fmt(*check, project.as_deref()),
        Cmd::Preview { build, out } => cmd_preview(build, out.as_deref()),
        Cmd::Lsp { .. } => cmd_lsp(),
        Cmd::Studio { dir } => cmd_studio(dir.as_deref()),
        Cmd::Pack {
            command: PackCmd::Sync { game, game_dir },
        } => cmd_pack_sync(game.as_deref(), game_dir.as_deref()),
        Cmd::Loc { command } => cmd_loc(command),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failed) => ExitCode::FAILURE,
    }
}
