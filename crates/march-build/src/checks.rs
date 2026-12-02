//! Track G's checks (`march_check`) in the build tool: lints and save checks
//! after compiling, the mod conflict checker and the `error.log` translator.

use crate::build::CheckEnv;
use crate::compiler::BuiltAssets;
use crate::error::BuildError;
use crate::session::Session;
use march_check::{
    ConflictInput, LintContext, LogTarget, OtherMod, Program, SavedIds, TestIndex, TestReport,
    build_ids_file_name, check_conflicts, installed_ids_file_name, installed_mods, lint,
    parse_test_log, read_descriptor, read_mod_files, save_compat, scan_sprites, sprites_in_files,
    stale_ids, tests_file_name, translate_log,
};
use march_diagnostics::{Diagnostic, FileId};
use march_gamepack::checks::CheckRules;
use march_gamepack::{GamePack, Os};
use march_project::ids::IdRegistry;
use march_project::paths::SourceMap;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

fn rules(pack: &dyn GamePack) -> CheckRules {
    pack.check_rules().cloned().unwrap_or_default()
}

/// Lints, stale `march.ids.toml` entries and save compatibility against the
/// last installed build of the same kind (`installed_ids_file_name` next to
/// `record`, written by `march install`; nothing to compare before one),
/// this build kind recorded at `record`
/// (`target/<variant>/` + `build_ids_file_name`). An entry is stale only
/// when neither this build nor any other build kind recorded in
/// `target/*/` used it. Known sprites (W1106):
/// `own_sprites` ([`own_sprites`]) and the sprite files below `env.sprite_roots`
/// (skipped when those hold no sprite at all). Returns the
/// diagnostics and this build's IDs (to be written next to the source map).
pub(crate) fn program_checks(
    program: &Program,
    pack: &dyn GamePack,
    ids: &IdRegistry,
    own_sprites: BTreeSet<String>,
    record: &Path,
    mod_id: &str,
    env: &CheckEnv,
) -> (Vec<Diagnostic>, SavedIds) {
    let rules = rules(pack);
    let known_sprites = match &rules.sprites {
        Some(rule) if !env.sprite_roots.is_empty() => {
            let found: BTreeSet<String> = env
                .sprite_roots
                .iter()
                .flat_map(|root| scan_sprites(root, rule))
                .collect();
            // Roots without a single sprite are not a game install (wrong
            // `--game-dir`): every game sprite would be reported missing.
            (!found.is_empty()).then(|| {
                let mut known = own_sprites;
                known.extend(found);
                known
            })
        }
        _ => None,
    };
    let ctx = LintContext {
        rules: &rules,
        pack: pack.data(),
        known_sprites: known_sprites.as_ref(),
    };
    let mut diags = lint(program, &ctx);
    let elsewhere = used_keys_elsewhere(record, mod_id);
    diags.extend(stale_ids(ids, &program.used_id_keys, &elsewhere));
    let current = SavedIds::collect(program, &rules, pack.data());
    let debug = record
        .file_name()
        .is_some_and(|n| *n == *build_ids_file_name(mod_id, true));
    let installed = record.with_file_name(installed_ids_file_name(mod_id, debug));
    if let Some(previous) = read_ids(&installed) {
        diags.extend(save_compat(&previous, &current, program));
    }
    (diags, current)
}

fn read_ids(path: &Path) -> Option<SavedIds> {
    SavedIds::from_json(&fs::read_to_string(path).ok()?).ok()
}

/// `march.ids.toml` keys used by the other build kinds recorded in
/// `target/*/` (every variant, debug and not), except `own_record`.
fn used_keys_elsewhere(own_record: &Path, mod_id: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(Ok(variants)) = own_record.parent().and_then(Path::parent).map(fs::read_dir) else {
        return out;
    };
    for dir in variants.flatten() {
        for debug in [false, true] {
            let path = dir.path().join(build_ids_file_name(mod_id, debug));
            if path != own_record
                && let Some(ids) = read_ids(&path)
            {
                out.extend(ids.used_keys);
            }
        }
    }
    out
}

/// This build's sprites: the asset stage's `IconSprite::sprites` and sprite
/// files among the generated files (e.g. raw `@file` blocks).
pub(crate) fn own_sprites(
    pack: &dyn GamePack,
    generated: &BTreeMap<&str, &[u8]>,
    assets: &BuiltAssets,
) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = assets
        .icons
        .iter()
        .flat_map(|i| i.sprites.iter().cloned())
        .collect();
    if let Some(rule) = pack.check_rules().and_then(|r| r.sprites.as_ref()) {
        out.extend(sprites_in_files(
            generated.iter().map(|(k, v)| (*k, *v)),
            rule,
        ));
    }
    out
}

/// The game's error log: the pack's `error_log` rule, relative to the parent
/// of its user mod folder.
pub fn error_log_path(pack: &dyn GamePack) -> Option<PathBuf> {
    let rel = pack.check_rules()?.error_log.clone()?;
    let mod_dir = pack.default_mod_dir(Os::current())?;
    Some(mod_dir.parent()?.join(rel))
}

/// The game's log the test runner writes to (`march test --results`): the
/// pack's `[tests] log`, relative to the parent of its user mod folder.
pub fn test_log_path(pack: &dyn GamePack) -> Option<PathBuf> {
    let rel = pack.check_rules()?.tests.as_ref()?.log.clone();
    let mod_dir = pack.default_mod_dir(Os::current())?;
    Some(mod_dir.parent()?.join(rel))
}

fn canonical(p: &Path) -> PathBuf {
    dunce::canonicalize(p).unwrap_or_else(|_| p.to_owned())
}

impl Session<'_> {
    /// `target/<variant>/` and `target/<variant>/<mod_id>/` of the last build.
    fn built(&self) -> (PathBuf, PathBuf) {
        let out = self.project.root.join("target").join(&self.variant.name);
        let mod_dir = out.join(&self.project.manifest.r#mod.id);
        (out, mod_dir)
    }

    fn require_build(&self) -> Result<(PathBuf, PathBuf), BuildError> {
        let (out, mod_dir) = self.built();
        if mod_dir.is_dir() {
            Ok((out, mod_dir))
        } else {
            Err(BuildError::Invalid(format!(
                "nothing is built for variant `{}` yet; run `march build` first",
                self.variant.name
            )))
        }
    }

    /// The build environment for checks: sprites of the game install and
    /// of the `[mods]` this mod depends on.
    pub fn check_env(&self) -> CheckEnv {
        CheckEnv {
            sprite_roots: self
                .game_install
                .iter()
                .cloned()
                .chain(self.mods.iter().filter_map(|m| m.location.clone()))
                .collect(),
            game_install: self.game_install.clone(),
            variant_mods: self
                .mods
                .iter()
                .filter(|m| self.variant.includes(&m.key))
                .filter_map(|m| m.location.clone())
                .collect(),
        }
    }

    /// Conflicts between the last build of this mod and the mods installed
    /// in `mod_dir` (default: the game's mod folder), the `[mods]` this mod
    /// depends on and the base game. This mod's own installed copy is not
    /// another mod.
    pub fn conflicts(&self, mod_dir: Option<&Path>) -> Result<Vec<Diagnostic>, BuildError> {
        let (_, built) = self.require_build()?;
        let files = read_mod_files(&built);
        let mod_id = &self.project.manifest.r#mod.id;
        let mut replace_paths = fs::read_to_string(built.join("descriptor.mod"))
            .map(|t| read_descriptor(&t).replace_paths)
            .unwrap_or_default();

        let mod_dir = mod_dir
            .map(Path::to_owned)
            .or_else(|| self.pack.default_mod_dir(Os::current()));
        let own: BTreeSet<PathBuf> = [
            Some(built.clone()),
            mod_dir.as_ref().map(|d| d.join(mod_id)),
        ]
        .into_iter()
        .flatten()
        .map(|p| canonical(&p))
        .collect();
        let mut others: Vec<OtherMod> = Vec::new();
        let mut seen = own;
        // Declared dependencies are always loaded with this mod: their
        // replace_paths hide base-game folders.
        for status in &self.mods {
            let Some(root) = &status.location else {
                continue;
            };
            if !seen.insert(canonical(root)) {
                continue;
            }
            let rp = fs::read_to_string(root.join("descriptor.mod"))
                .map(|t| read_descriptor(&t).replace_paths)
                .unwrap_or_default();
            replace_paths.extend(rp.iter().cloned());
            others.push(OtherMod {
                name: status.key.clone(),
                root: root.clone(),
                replace_paths: rp,
            });
        }
        if let Some(dir) = &mod_dir {
            for (descriptor, other) in installed_mods(dir) {
                let is_own = descriptor.file_stem().is_some_and(|s| s == mod_id.as_str());
                if !is_own && seen.insert(canonical(&other.root)) {
                    others.push(other);
                }
            }
        }
        let rules = rules(&*self.pack);
        Ok(check_conflicts(
            &ConflictInput {
                files: &files,
                replace_paths: &replace_paths,
                others: &others,
                base_game: self.game_install.as_deref(),
            },
            &rules,
        ))
    }

    /// The game's error log for this game, if the pack knows where it is.
    pub fn error_log_path(&self) -> Option<PathBuf> {
        error_log_path(&*self.pack)
    }

    /// W1120 for every entry of the error log at `log` about the last
    /// build's files, mapped to `.march` source through its source map.
    pub fn translate_log(&self, log: &Path) -> Result<Vec<Diagnostic>, BuildError> {
        let (out, built) = self.require_build()?;
        let bytes = fs::read(log).map_err(BuildError::io(log))?;
        let text = String::from_utf8_lossy(&bytes);
        let map_path = out.join(format!("{}.marchmap.json", self.project.manifest.r#mod.id));
        let map = match fs::read_to_string(&map_path) {
            Ok(t) => SourceMap::from_json(&t)
                .map_err(|e| BuildError::Invalid(format!("{}: {e}", map_path.display())))?,
            Err(_) => SourceMap::default(),
        };
        let mut mod_files: BTreeSet<String> = read_mod_files(&built).into_keys().collect();
        mod_files.extend(map.entries.iter().map(|e| e.out_file.clone()));
        let file_ids: BTreeMap<String, FileId> = self
            .project
            .sources
            .files()
            .iter()
            .map(|f| (f.display.clone(), f.id))
            .collect();
        Ok(translate_log(
            &text,
            &LogTarget {
                mod_files: &mod_files,
                source_map: &map,
                file_ids: &file_ids,
            },
        ))
    }

    /// The game's log the tests write to, if the pack knows where it is.
    pub fn test_log_path(&self) -> Option<PathBuf> {
        test_log_path(&*self.pack)
    }

    /// `target/<variant>/<mod_id>.tests.json` of the last debug build.
    pub fn test_index(&self) -> Result<TestIndex, BuildError> {
        let (out, _) = self.built();
        let path = out.join(tests_file_name(&self.project.manifest.r#mod.id));
        let text = fs::read_to_string(&path).map_err(|_| {
            BuildError::Invalid(format!(
                "no tests are built for variant `{}`; run `march test` first",
                self.variant.name
            ))
        })?;
        TestIndex::from_json(&text)
            .map_err(|e| BuildError::Invalid(format!("{}: {e}", path.display())))
    }

    /// The latest test run in the game's log at `log` against the built
    /// tests.
    pub fn test_report(&self, log: &Path) -> Result<TestReport, BuildError> {
        let index = self.test_index()?;
        let bytes = fs::read(log).map_err(BuildError::io(log))?;
        let runs = parse_test_log(&String::from_utf8_lossy(&bytes));
        Ok(TestReport::new(&index, &runs))
    }
}
