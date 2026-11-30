mod packs;
mod tools;

use clap::{Args, Parser, Subcommand};
use march_build::BuildError;
use march_build::build::{BuildMode, BuildReport};
use march_build::new::{NewOptions, new_project};
use march_build::project::{LoadOptions, Project, find_root};
use march_build::render::render_all;
use march_build::session::{Options, PackRegistration, Session};
use march_build::source::SourceDb;
use march_build::tools::run_fmt;
use march_build::variant::VariantSpec;
use march_build::watch::watch;
use march_diagnostics::Diagnostic;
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
    },
    /// Rebuild and reinstall whenever sources, assets or mod.toml change
    Watch {
        #[command(flatten)]
        build: BuildArgs,
        #[arg(long, value_name = "DIR")]
        mod_dir: Option<PathBuf>,
        /// Only rebuild, do not install
        #[arg(long)]
        no_install: bool,
    },
    /// Format the project's .march files
    Fmt {
        /// Report files that would change, write nothing
        #[arg(long)]
        check: bool,
        #[arg(short = 'C', long = "project", value_name = "DIR")]
        project: Option<PathBuf>,
    },
    /// Run the language server on stdin/stdout
    Lsp,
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
    #[arg(long, value_name = "DIR")]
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
    std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none()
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

/// Builds (and prints diagnostics); `Err` when there were errors.
fn build(session: &Session, mode: BuildMode) -> Result<BuildReport, Failed> {
    let compiler = tools::compiler();
    let report = session.build(&*compiler, mode).map_err(report_error)?;
    print_diagnostics(&report.diagnostics, &session.project.sources);
    if report.has_errors() {
        Err(Failed)
    } else {
        Ok(report)
    }
}

fn cmd_new(path: &Path, id: Option<String>, game: Option<String>) -> Result<(), Failed> {
    let registration = match &game {
        Some(g) => packs().iter().find(|p| p.id == g),
        None => packs().first(),
    };
    let Some(registration) = registration else {
        let known: Vec<&str> = packs().iter().map(|p| p.id).collect();
        eprintln!(
            "error: no game pack `{}`; available: {}",
            game.unwrap_or_default(),
            known.join(", ")
        );
        return Err(Failed);
    };
    new_project(&NewOptions {
        path: path.to_owned(),
        id,
        game: registration.id.to_owned(),
        game_version: registration.game_version.to_owned(),
        main_template: registration.main_template.to_owned(),
    })
    .map_err(report_error)?;
    println!("Created {}", path.display());
    Ok(())
}

fn cmd_build(args: &BuildArgs, mode: BuildMode) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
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

fn cmd_install(args: &BuildArgs, mod_dir: Option<&Path>) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    let report = build(&session, BuildMode::Write)?;
    let installed = session.install(&report, mod_dir).map_err(report_error)?;
    println!("Installed into {}", installed.folder.display());
    Ok(())
}

/// One watch cycle: reload the project (mod.toml may have changed), build,
/// install, print how to reload in game.
fn watch_cycle(args: &BuildArgs, mod_dir: Option<&Path>, install: bool) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    let report = build(&session, BuildMode::Write)?;
    if install {
        let installed = session.install(&report, mod_dir).map_err(report_error)?;
        println!("Installed into {}", installed.folder.display());
    } else {
        println!("Built → {}", report.mod_dir.display());
    }
    for line in (session.registration.reload_hint)(&report.changed) {
        println!("{line}");
    }
    Ok(())
}

fn cmd_watch(args: &BuildArgs, mod_dir: Option<&Path>, no_install: bool) -> Result<(), Failed> {
    let session = Session::open(&args.options(), packs()).map_err(report_error)?;
    let root = session.project.root.clone();
    let libs = session.path_library_roots();
    drop(session);
    let _ = watch_cycle(args, mod_dir, !no_install);
    println!("Watching {} for changes (Ctrl-C to stop)…", root.display());
    watch(&root, &libs, Duration::from_millis(300), |_| {
        let _ = watch_cycle(args, mod_dir, !no_install);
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

fn cmd_lsp() -> Result<(), Failed> {
    let Some(server) = tools::language_server() else {
        return Err(not_available("lsp"));
    };
    server.run().map_err(|e| {
        eprintln!("error: {e}");
        Failed
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match &cli.command {
        Cmd::New { path, id, game } => cmd_new(path, id.clone(), game.clone()),
        Cmd::Build(args) => cmd_build(args, BuildMode::Write),
        Cmd::Check {
            build,
            conflicts: true,
            mod_dir,
        } => cmd_conflicts(build, mod_dir.as_deref()),
        Cmd::Check { build, .. } => cmd_build(build, BuildMode::Check),
        Cmd::Log { build, log } => cmd_log(build, log.as_deref()),
        Cmd::Install { build, mod_dir } => cmd_install(build, mod_dir.as_deref()),
        Cmd::Watch {
            build,
            mod_dir,
            no_install,
        } => cmd_watch(build, mod_dir.as_deref(), *no_install),
        Cmd::Fmt { check, project } => cmd_fmt(*check, project.as_deref()),
        Cmd::Lsp => cmd_lsp(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failed) => ExitCode::FAILURE,
    }
}
