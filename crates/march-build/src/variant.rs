//! Build variants (spec §15, contract 3 §2).
//!
//! The mods a build includes: every `[mods]` key that no `[variants]` entry
//! names (always included) plus the selected variant's `with` list (or the
//! `--with` keys). `mod("key")` in MARCH code is true for exactly these.

use crate::codes;
use crate::source::manifest_span;
use march_diagnostics::Diagnostic;
use march_project::Manifest;
use std::collections::BTreeSet;

pub const DEFAULT_VARIANT: &str = "default";

/// What the command line asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum VariantSpec {
    /// `march build`: variant `default` (`[variants.default]` if declared).
    #[default]
    Default,
    /// `--variant <name>`.
    Named(String),
    /// `--with <key>` (repeatable): ad-hoc variant named `<key>+<key>…`.
    With(Vec<String>),
}

/// The variant being built. Output goes to `target/<name>/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub name: String,
    /// `[mods]` keys included in this build, sorted.
    pub mods: Vec<String>,
    /// `--debug`: `@debugOnly` and `@if(debug)` code is included.
    pub debug: bool,
}

impl Variant {
    pub fn includes(&self, mod_key: &str) -> bool {
        self.mods.iter().any(|m| m == mod_key)
    }
}

fn unknown(message: String, help: String) -> Diagnostic {
    Diagnostic::error(codes::UNKNOWN_VARIANT, message, manifest_span()).with_help(help)
}

fn folder_safe(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.'))
}

pub fn resolve_variant(
    manifest: &Manifest,
    spec: &VariantSpec,
    debug: bool,
) -> Result<Variant, Diagnostic> {
    let named: BTreeSet<&String> = manifest.variants.values().flat_map(|v| &v.with).collect();
    let mut mods: BTreeSet<String> = manifest
        .mods
        .keys()
        .filter(|k| !named.contains(k))
        .cloned()
        .collect();
    let name = match spec {
        VariantSpec::Default => {
            if let Some(v) = manifest.variants.get(DEFAULT_VARIANT) {
                mods.extend(v.with.iter().cloned());
            }
            DEFAULT_VARIANT.to_owned()
        }
        VariantSpec::Named(name) => {
            let Some(v) = manifest.variants.get(name) else {
                let known: Vec<&str> = manifest.variants.keys().map(String::as_str).collect();
                return Err(unknown(
                    format!("unknown build variant `{name}`"),
                    if known.is_empty() {
                        "mod.toml declares no [variants]".to_owned()
                    } else {
                        format!("variants in mod.toml: {}", known.join(", "))
                    },
                ));
            };
            mods.extend(v.with.iter().cloned());
            name.clone()
        }
        VariantSpec::With(keys) => {
            let mut keys = keys.clone();
            keys.sort();
            keys.dedup();
            if let Some(k) = keys.iter().find(|k| !manifest.mods.contains_key(*k)) {
                let known: Vec<&str> = manifest.mods.keys().map(String::as_str).collect();
                return Err(unknown(
                    format!("`--with {k}`: `{k}` is not a key of [mods]"),
                    format!("[mods] keys: {}", known.join(", ")),
                ));
            }
            mods.extend(keys.iter().cloned());
            keys.join("+")
        }
    };
    if !folder_safe(&name) {
        return Err(unknown(
            format!("variant name `{name}` cannot be used as a folder name"),
            "use letters, digits, `_`, `-`, `+` and `.`".to_owned(),
        ));
    }
    Ok(Variant {
        name,
        mods: mods.into_iter().collect(),
        debug,
    })
}

/// The manifest handed to `GamePack::descriptor`: `[mods]` reduced to the
/// mods this variant includes (they become descriptor dependencies).
pub fn descriptor_manifest(manifest: &Manifest, variant: &Variant) -> Manifest {
    let mut m = manifest.clone();
    m.mods.retain(|k, _| variant.includes(k));
    m
}
