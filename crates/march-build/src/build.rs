//! `march build` / `march check`: compile, then write
//! `target/<variant>/<mod_id>/…`, the descriptor, the source map and
//! `march.ids.toml` (contract 3 §6). Nothing is written if any error exists.
//! Debug builds also get the pack's test runner and
//! `target/<variant>/<mod_id>.tests.json` (`march test`).

use crate::assets::build_assets;
use crate::codes;
use crate::compiler::{BuiltAssets, Compiler};
use crate::error::BuildError;
use crate::loc::translated_files;
use crate::project::{IDS_FILE, LOCK_FILE, Project};
use crate::source::manifest_span;
use crate::variant::{Variant, descriptor_manifest};
use march_check::{SourceText, tests_file_name};
use march_diagnostics::{Diagnostic, FileId, Severity};
use march_gamepack::GamePack;
use march_pdx::{LocFile, write_script};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildMode {
    /// `march build`: write output when there are no errors.
    Write,
    /// `march check`: run everything, write nothing.
    Check,
}

/// What the checks need beyond the project: folders whose sprite
/// definitions count as existing (game install, `[mods]` folders). Without
/// any, missing-icon warnings (W1106) are skipped.
#[derive(Debug, Clone, Default)]
pub struct CheckEnv {
    pub sprite_roots: Vec<PathBuf>,
    /// The game install, for changes on top of the game's own files (a
    /// starting-position `setup`); `None`: such changes are E0909.
    pub game_install: Option<PathBuf>,
    /// Folders of the `[mods]` this variant includes, in `mod.toml` order:
    /// a patched game file is the one as it stands after them
    /// ([`crate::mods::game_file_layers`]).
    pub variant_mods: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct BuildReport {
    pub diagnostics: Vec<Diagnostic>,
    /// `target/<variant>/`.
    pub out_dir: PathBuf,
    /// `target/<variant>/<mod_id>/`.
    pub mod_dir: PathBuf,
    /// Files of the mod folder written because they are new or changed,
    /// relative to the mod folder, forward slashes, sorted.
    pub changed: Vec<String>,
    /// Whether anything was written (false on errors and in check mode).
    pub written: bool,
    /// What was built from `icons/` and `flags/` (also in check mode).
    pub assets: BuiltAssets,
    /// The compiler's default-language localisation (`CompileResult::loc`).
    pub loc: Option<LocFile>,
}

impl BuildReport {
    pub fn has_errors(&self) -> bool {
        has_errors(&self.diagnostics)
    }
}

pub fn has_errors(diags: &[Diagnostic]) -> bool {
    diags.iter().any(|d| d.severity == Severity::Error)
}

/// `Some(normalised)` when `path` is a plain relative path with forward
/// slashes that stays inside its folder.
pub fn safe_relative(path: &str) -> Option<String> {
    let ok = !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    ok.then(|| path.to_owned())
}

fn bad_path(message: String) -> Diagnostic {
    Diagnostic::error(codes::INVALID_OUTPUT_PATH, message, manifest_span())
}

/// Runs the compile stage and, in [`BuildMode::Write`] without errors,
/// synchronises the output folder with the result.
pub fn build(
    project: &Project,
    variant: &Variant,
    pack: &dyn GamePack,
    compiler: &dyn Compiler,
    mode: BuildMode,
) -> Result<BuildReport, BuildError> {
    build_checked(project, variant, pack, compiler, mode, &CheckEnv::default())
}

/// [`build`] with what the checks need to know about the system.
pub fn build_checked(
    project: &Project,
    variant: &Variant,
    pack: &dyn GamePack,
    compiler: &dyn Compiler,
    mode: BuildMode,
    env: &CheckEnv,
) -> Result<BuildReport, BuildError> {
    let mod_id = &project.manifest.r#mod.id;
    let out_dir = project.root.join("target").join(&variant.name);
    let mod_dir = out_dir.join(mod_id);
    let asset_build = build_assets(project, pack)?;
    let result = compiler.compile_with_assets(project, variant, pack, &asset_build.assets);
    let mut diagnostics = asset_build.diagnostics;
    diagnostics.extend(result.diagnostics);
    let translated = match &result.loc {
        Some(source) => {
            let (files, mut diags) = translated_files(project, pack, source)?;
            diagnostics.append(&mut diags);
            files
        }
        None => Vec::new(),
    };

    // Everything below target/<variant>/, keyed by forward-slash path.
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for f in result
        .files
        .into_iter()
        .chain(asset_build.files)
        .chain(translated)
    {
        match safe_relative(&f.path) {
            None => diagnostics.push(bad_path(format!(
                "generated file path `{}` is not a relative path inside the mod folder",
                f.path
            ))),
            Some(p) => {
                if files.insert(format!("{mod_id}/{p}"), f.bytes).is_some() {
                    diagnostics.push(bad_path(format!("two outputs write `{p}`")));
                }
            }
        }
    }
    let (patched, patch_diags) = crate::game_patch::patched_files(&result.patches, pack, env);
    diagnostics.extend(patch_diags);
    for (p, bytes) in patched {
        if files.insert(format!("{mod_id}/{p}"), bytes).is_some() {
            diagnostics.push(bad_path(format!("two outputs write `{p}`")));
        }
    }
    let manifest = descriptor_manifest(&project.manifest, variant);
    for (path, bytes) in pack.descriptor(&manifest, &mod_dir) {
        let shown = path.to_string_lossy().replace('\\', "/");
        match safe_relative(&shown) {
            None => diagnostics.push(bad_path(format!(
                "the game pack's descriptor path `{shown}` is not inside target/{}/",
                variant.name
            ))),
            Some(p) => {
                if files.insert(p.clone(), bytes).is_some() {
                    diagnostics.push(bad_path(format!(
                        "the descriptor and a generated file both write `{p}`"
                    )));
                }
            }
        }
    }
    files.insert(
        format!("{mod_id}.marchmap.json"),
        result.source_map.to_json().into_bytes(),
    );
    if let Some(program) = &result.program {
        let prefix = format!("{mod_id}/");
        let generated: BTreeMap<&str, &[u8]> = files
            .iter()
            .filter_map(|(k, v)| Some((k.strip_prefix(&prefix)?, v.as_slice())))
            .collect();
        let ids = result.ids.as_ref().unwrap_or(&project.ids);
        let own_sprites = crate::checks::own_sprites(pack, &generated, &asset_build.assets);
        let (diags, saved) = crate::checks::program_checks(
            program,
            pack,
            ids,
            own_sprites,
            &out_dir.join(march_check::build_ids_file_name(mod_id, variant.debug)),
            mod_id,
            env,
        );
        diagnostics.extend(diags);
        let mut saved = saved;
        saved.numbered = numbered_record(&result.numbered);
        let record = out_dir.join(march_check::build_ids_file_name(mod_id, variant.debug));
        diagnostics.extend(numbers_changed(&record, &result.numbered));
        files.insert(
            march_check::build_ids_file_name(mod_id, variant.debug),
            saved.to_json().into_bytes(),
        );
    }
    if mode != BuildMode::Check {
        diagnostics.extend(unnumbered(&result.numbered));
    }
    // `march test`: only debug builds contain the test runner.
    if variant.debug
        && let Some(program) = &result.program
        && let Some(rules) = pack.check_rules().and_then(|r| r.tests.as_ref())
    {
        let sources: BTreeMap<FileId, SourceText> = project
            .sources
            .files()
            .iter()
            .map(|f| {
                let text = SourceText {
                    display: &f.display,
                    text: &f.text,
                };
                (f.id, text)
            })
            .collect();
        match march_check::test_runner(program, pack, rules, &sources) {
            Ok(Some((output, index))) => {
                for f in output.files {
                    let Some(p) = safe_relative(&f.path) else {
                        diagnostics.push(bad_path(format!(
                            "test runner path `{}` is not a relative path inside the mod folder",
                            f.path
                        )));
                        continue;
                    };
                    let bytes = write_script(&f.nodes).into_bytes();
                    if files.insert(format!("{mod_id}/{p}"), bytes).is_some() {
                        diagnostics.push(bad_path(format!("two outputs write `{p}`")));
                    }
                }
                files.insert(tests_file_name(mod_id), index.to_json().into_bytes());
            }
            Ok(None) => {}
            Err(diags) => diagnostics.extend(diags),
        }
    }

    let mut report = BuildReport {
        diagnostics,
        out_dir,
        mod_dir,
        changed: Vec::new(),
        written: false,
        assets: asset_build.assets,
        loc: result.loc,
    };
    if mode == BuildMode::Check || report.has_errors() {
        return Ok(report);
    }

    let prefix = format!("{mod_id}/");
    let (inside, outside): (BTreeMap<_, _>, BTreeMap<_, _>) =
        files.into_iter().partition(|(k, _)| k.starts_with(&prefix));
    let inside: BTreeMap<String, Vec<u8>> = inside
        .into_iter()
        .map(|(k, v)| (k[prefix.len()..].to_owned(), v))
        .collect();
    report.changed = sync_dir(&report.mod_dir, &inside)?;
    for (rel, bytes) in &outside {
        write_if_changed(&report.out_dir.join(rel), bytes)?;
    }
    // A debug build without tests leaves no index of earlier tests behind.
    let tests_index = tests_file_name(mod_id);
    if variant.debug && !outside.contains_key(&tests_index) {
        let path = report.out_dir.join(tests_index);
        if path.exists() {
            fs::remove_file(&path).map_err(BuildError::io(&path))?;
        }
    }
    if let Some(ids) = &result.ids
        && *ids != project.ids
    {
        let path = project.root.join(IDS_FILE);
        fs::write(&path, ids.to_toml()).map_err(BuildError::io(&path))?;
    }
    if project.lock_changed {
        let path = project.root.join(LOCK_FILE);
        fs::write(&path, project.lock.to_toml()).map_err(BuildError::io(&path))?;
    }
    report.written = true;
    Ok(report)
}

/// Writes `bytes` unless the file already holds exactly them. Returns
/// whether it wrote.
pub(crate) fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool, BuildError> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(BuildError::io(parent))?;
    }
    fs::write(path, bytes).map_err(BuildError::io(path))?;
    Ok(true)
}

/// Makes `dir` hold exactly `files` (relative forward-slash paths): writes
/// new and changed files, deletes others, removes emptied folders. Returns
/// the written paths, sorted.
pub(crate) fn sync_dir(
    dir: &Path,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<String>, BuildError> {
    fs::create_dir_all(dir).map_err(BuildError::io(dir))?;
    remove_stale(dir, dir, files)?;
    let mut changed = Vec::new();
    for (rel, bytes) in files {
        if write_if_changed(&dir.join(rel), bytes)? {
            changed.push(rel.clone());
        }
    }
    Ok(changed)
}

/// Deletes files below `dir` that are not in `keep`; returns whether `dir`
/// ended up empty (and was removed, unless it is `base`).
fn remove_stale(
    base: &Path,
    dir: &Path,
    keep: &BTreeMap<String, Vec<u8>>,
) -> Result<bool, BuildError> {
    let mut empty = true;
    for entry in fs::read_dir(dir).map_err(BuildError::io(dir))? {
        let path = entry.map_err(BuildError::io(dir))?.path();
        let meta = fs::symlink_metadata(&path).map_err(BuildError::io(&path))?;
        if meta.is_dir() {
            if !remove_stale(base, &path, keep)? {
                empty = false;
            }
        } else {
            let rel = crate::project::slash(path.strip_prefix(base).expect("below base"));
            if keep.contains_key(&rel) {
                empty = false;
            } else {
                fs::remove_file(&path).map_err(BuildError::io(&path))?;
            }
        }
    }
    if empty && dir != base {
        fs::remove_dir(dir).map_err(BuildError::io(dir))?;
    }
    Ok(empty)
}

/// `<mod_id>.ids.json`'s `numbered`: kind → key → number (objects that got
/// a number; contract 3 §4).
fn numbered_record(
    numbered: &[march_project::ids::NumberedObject],
) -> BTreeMap<String, BTreeMap<String, u32>> {
    let mut out: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    for o in numbered.iter().filter(|o| !o.degraded) {
        out.entry(o.kind.clone())
            .or_default()
            .insert(o.key.clone(), o.number);
    }
    out
}

/// W0705 for each numbered object whose number differs from the one the
/// last build of this kind recorded at `record`.
fn numbers_changed(
    record: &Path,
    numbered: &[march_project::ids::NumberedObject],
) -> Vec<Diagnostic> {
    let Some(previous) = std::fs::read_to_string(record)
        .ok()
        .and_then(|t| march_check::SavedIds::from_json(&t).ok())
    else {
        return Vec::new();
    };
    numbered
        .iter()
        .filter(|o| !o.degraded)
        .filter_map(|o| {
            let before = *previous.numbered.get(&o.kind)?.get(&o.key)?;
            (before != o.number).then(|| {
                Diagnostic::warning(
                    codes::NUMBER_CHANGED,
                    format!(
                        "{} `{}` is number {} in this build, {before} in the last one: saves made before do not match",
                        o.kind, o.name, o.number
                    ),
                    o.span,
                )
                .with_help(format!(
                    "{} numbers follow the mod's list after the game's own, without gaps: removing or adding one before it, or a game update that adds {}s, moves it",
                    o.kind, o.kind
                ))
            })
        })
        .collect()
}

/// E0705 for each numbered object the build could not number (no game data).
fn unnumbered(numbered: &[march_project::ids::NumberedObject]) -> Vec<Diagnostic> {
    numbered
        .iter()
        .filter(|o| o.degraded)
        .map(|o| {
            Diagnostic::error(
                codes::NUMBERED_WITHOUT_GAME,
                format!(
                    "{} `{}` needs the game's data to get its number (after the game's {}s), and none was read",
                    o.kind, o.name, o.kind
                ),
                o.span,
            )
            .with_help("pass `--game-dir <game folder>` (or set MARCH_GAME_DIR) so the build can read the game's data")
        })
        .collect()
}
