//! Game pack data: scopes, effects, triggers, properties (operator sugar),
//! scope links, iterators and enums. Loaded from TOML; see
//! `docs/contracts/02-game-pack.md`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeDef {
    /// MARCH type name, e.g. `State`.
    pub name: String,
    /// Name in the game's documentation, e.g. `STATE`.
    pub game_name: String,
    /// Objects of this scope can be named by a bare identifier (`BEL`).
    /// Otherwise only the call form `State(6)` names one.
    #[serde(default)]
    pub bare_literal: bool,
    /// Name of the compile-time list of all objects of this scope from the
    /// installed game (`states`). `GameData::objects` is keyed by `name`.
    #[serde(default)]
    pub list: Option<String>,
    /// Trigger that checks "this scope is X" (`tag` for countries, `state`
    /// for states): `x == y` on scopes of this type lowers to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals_trigger: Option<String>,
    /// Effect that runs its block in every object of this scope type, from
    /// any scope (`every_<scope>`). `extend` variables of this type with a
    /// non-zero default are set with it when a game starts
    /// (`GamePack::startup_effects`); without it such a default is E0311.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every_effect: Option<String>,
    /// Objects of this type are values only, never a scope the game can
    /// enter (a map province passed to province parameters). Using one as
    /// a scope (`Province(5).x`, `Province(5).f()`) is E0301.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reference_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    Int,
    Fixed,
    Bool,
    Ident,
    String,
    Scope(String),
    Enum(String),
    /// A reference of this kind: a construct's `defines` kind (`Event`,
    /// `Focus`) or a pack-defined kind (`Flag`, `Idea`), e.g. declared with
    /// `extern`. Written as the referenced game-side name.
    Ref(String),
    /// Unknown shape: passed through as written (generated layer default).
    Raw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamUnit {
    Percent,
    Days,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamDef {
    /// `value` for single-value effects (`add_political_power = 50`),
    /// otherwise the block key (`level` in `{ level = 2 }`).
    pub name: String,
    /// Name of the argument in MARCH (`delay` in `fire(e, delay: 3 days)`)
    /// when it differs from the game key (`days`). Defaults to `name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub march_name: Option<String>,
    pub ty: ParamType,
    #[serde(default)]
    pub accepts_variable: bool,
    #[serde(default)]
    pub unit: Option<ParamUnit>,
    #[serde(default)]
    pub optional: bool,
    /// For `{ ref = … }` parameters of calls sharing one `march_name`
    /// (overloads): what the referenced declaration must be for this call
    /// to be chosen, e.g. `{ scope = "Country", news = "yes" }` (`scope` =
    /// its `for` scope type, other keys = its `Bool` fields as `yes`/`no`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ref_match: BTreeMap<String, String>,
    /// Editor label of the parameter ("Days", "Target country"); §4.9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl ParamDef {
    /// The argument name used in MARCH calls.
    pub fn march_name(&self) -> &str {
        self.march_name.as_deref().unwrap_or(&self.name)
    }
}

/// One effect or trigger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallDef {
    pub game_name: String,
    /// Defaults to `camel_case(game_name)`.
    #[serde(default)]
    pub march_name: String,
    /// MARCH scope type names; empty = any scope.
    pub scopes: Vec<String>,
    #[serde(default)]
    pub params: Vec<ParamDef>,
    #[serde(default)]
    pub description: String,
    /// Editor label ("Add political power"); §4.9. Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Editor group in the "+ add" menu ("Politics"); §4.9. Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

pub type EffectDef = CallDef;
pub type TriggerDef = CallDef;

/// Operator forms a property supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sugar {
    /// `prop += v` / `prop -= v` → `effect = v` / `effect = -v`.
    AddAssign,
    /// `prop = v` → `effect = v`.
    Assign,
    /// `prop < v` etc. → `trigger < v`.
    Compare,
    /// `prop` / `!prop` as a condition → `trigger = yes` / `NOT = { trigger = yes }`.
    BoolProperty,
    /// `prop == v` → `trigger = v` (enums, tags).
    Equals,
}

/// A readable/writable property of a scope, giving operator syntax to
/// effects and triggers: `stability += 5%`, `stability < 30%`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropertyDef {
    pub name: String,
    pub scope: String,
    #[serde(default)]
    pub effect: Option<String>,
    #[serde(default)]
    pub trigger: Option<String>,
    pub kinds: Vec<Sugar>,
    #[serde(default)]
    pub unit: Option<ParamUnit>,
    #[serde(default)]
    pub ty: Option<ParamType>,
    /// For block effects: which parameter receives the value.
    #[serde(default)]
    pub value_param: Option<String>,
    /// For block effects: fixed parameters written alongside the value.
    #[serde(default)]
    pub fixed: BTreeMap<String, String>,
    /// The game value cannot be reduced with the effect (building levels):
    /// `-=` is an error, and so is `+=` with a negative constant.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub add_only: bool,
    /// The game value that holds the property's current value, written as
    /// it is where the game reads a variable (`stability`,
    /// `building_level@dockyard`). Without it the property cannot be used in
    /// arithmetic (E0309).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Editor label ("Stability"); §4.9. Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Editor group ("Stability & war support"); §4.9. Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// A value the game computes and lets script read like a variable
/// (e.g. the game's documented "dynamic variables"): `stability`,
/// `num_of_factories`, `industrial_complex_level`. Read-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValueDef {
    /// As written in script; may carry a target (`building_level@dockyard`).
    pub game_name: String,
    /// Defaults to `camel_case(game_name)`.
    #[serde(default)]
    pub march_name: String,
    /// MARCH scope type names; empty = any scope (global values).
    #[serde(default)]
    pub scopes: Vec<String>,
    /// `int` or `fixed`; `None` (generated entries) reads as `Fixed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ty: Option<ParamType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<ParamUnit>,
    #[serde(default)]
    pub description: String,
}

/// `capital`, `owner`, … : one scope to another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkDef {
    pub march_name: String,
    pub game_name: String,
    pub from_scope: String,
    pub to_scope: String,
    /// How the link is written inside a target value (`OWNER` in
    /// `tag = PREV.OWNER`). `None`: it cannot be used in a target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Trigger of `from_scope` that checks "the linked scope is X" without
    /// changing scope (`is_owned_by` for `owner`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals_trigger: Option<String>,
    /// Editor label ("Capital state"); §4.9. Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IteratorDef {
    pub march_name: String,
    pub from_scope: String,
    pub to_scope: String,
    /// `every_owned_state`
    pub effect_form: String,
    /// `any_owned_state`
    #[serde(default)]
    pub trigger_form: Option<String>,
    /// Editor label ("Owned states"); §4.9. Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnumDef {
    pub name: String,
    /// (MARCH name, game name)
    #[serde(default)]
    pub values: Vec<(String, String)>,
    /// Values also come from the installed game: every `GameData::objects`
    /// entry of this kind is a value whose MARCH name is its game name
    /// (`career_officer`). Without game data for the kind (degraded mode)
    /// any identifier is accepted with W0301.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objects: Option<String>,
    /// `[prop, word]`: only the `objects` whose prop `prop` (space-separated
    /// words) contains `word`, or that have no such prop (`["roles",
    /// "navyLeader"]`: the traits an admiral takes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objects_with: Option<(String, String)>,
    /// The mod's own declarations are values too: references of kind
    /// `kind` whose field `field` is one of `values` (a pack's leader
    /// trait declarations of a kind that fits a role). Their game name is
    /// their generated ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared: Option<DeclaredValues>,
    /// Whole numbers are values too, written as they are (a map whose
    /// entries take either a number or one of the enum's names).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ints: bool,
}

/// [`EnumDef::declared`]: which of the mod's declarations an enum takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredValues {
    /// Reference kind (a construct's `defines`, `Trait`).
    pub kind: String,
    /// The declaration's enum field that decides (`kind`). Empty: every
    /// declaration of the kind is a value (`declared = { kind = "Idea" }`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub field: String,
    /// Accepted MARCH names of that field (`countryLeader`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
}

/// One value of an enum that carries scopes (contract 2 §4.10): a
/// declaration named by it whose construct says `scopes by object` has
/// its body typed with these scopes. Key: (`enum`, `game_name`). Each
/// object is also a value `(name, game_name)` of its enum (the enum is
/// made when no `[[enum]]` declares it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectDef {
    #[serde(rename = "enum")]
    pub enum_name: String,
    pub game_name: String,
    /// MARCH name; defaults to `camel_case(game_name)`.
    #[serde(default)]
    pub name: String,
    /// Scope type of `this` (and of `root`, unless `root` is given). None:
    /// the body runs in no scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub this: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// Scope type of `from`; None: `from` is untyped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Scope type of the game's `FROM.FROM`, reachable through an alias.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_from: Option<String>,
    /// Names for scopes in the body: alias → `this`, `root`, `from` or
    /// `from.from`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub aliases: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// The scopes of an [`ObjectDef`] ([`PackData::object_scopes`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectScopes {
    /// None: no scope.
    pub this: Option<String>,
    /// None: the same as `this`.
    pub root: Option<String>,
    pub from: Option<String>,
    pub from_from: Option<String>,
    /// alias → `this`, `root`, `from` or `from.from`.
    pub aliases: BTreeMap<String, String>,
}

/// One modifier the game knows (`stability_factor = -0.05` in a modifier
/// block). Key: `game_name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModifierDef {
    pub game_name: String,
    /// Defaults to `camel_case(game_name)`.
    #[serde(default)]
    pub march_name: String,
    /// `int`, `fixed` or `bool`; `None` reads as `fixed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ty: Option<ParamType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<ParamUnit>,
    /// The game's categories (`country`, `army`, …), for grouping.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// Display name for editors (`Stability`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// Editor group (`Politics`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Which values the game shows as good (green) in tooltips; `None`
    /// reads as [`GoodWhen::Higher`]. Editors colour previews with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub good_when: Option<GoodWhen>,
}

/// How the game colours a modifier's value in tooltips (its built-in
/// colour type; scripted modifiers write `color_type = good/bad/neutral`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GoodWhen {
    /// Positive values are good (stability, factory output).
    Higher,
    /// Positive values are bad (consumer goods, training time).
    Lower,
    /// Neither: the value is shown in the neutral colour.
    Neutral,
}

impl ModifierDef {
    /// [`ModifierDef::good_when`] with its default.
    pub fn good_when(&self) -> GoodWhen {
        self.good_when.unwrap_or(GoodWhen::Higher)
    }
}

/// Editor text for an entry defined elsewhere (contract 2 §4.9): `[[label]]`.
/// Names exactly one entry with one of `effect` / `trigger` (game name),
/// `property` (MARCH name, every scope unless `scope` is given), `link` or
/// `iterator` (MARCH name, every `from_scope`). Fills the entry's `label`,
/// `group` and parameter labels where the entry has none of its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Parameter labels by parameter `name` (the game key).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
}

impl LabelDef {
    fn key(&self) -> [Option<String>; 6] {
        [
            self.effect.clone(),
            self.trigger.clone(),
            self.property.clone(),
            self.scope.clone(),
            self.link.clone(),
            self.iterator.clone(),
        ]
    }
}

fn fill(slot: &mut Option<String>, value: &Option<String>) {
    if slot.is_none() {
        slot.clone_from(value);
    }
}

fn fill_params(params: &mut [ParamDef], labels: &BTreeMap<String, String>) {
    for p in params {
        if p.label.is_none() {
            p.label = labels.get(&p.name).cloned();
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackData {
    #[serde(default, rename = "scope")]
    pub scopes: Vec<ScopeDef>,
    #[serde(default, rename = "effect")]
    pub effects: Vec<EffectDef>,
    #[serde(default, rename = "trigger")]
    pub triggers: Vec<TriggerDef>,
    #[serde(default, rename = "property")]
    pub properties: Vec<PropertyDef>,
    #[serde(default, rename = "link")]
    pub links: Vec<LinkDef>,
    #[serde(default, rename = "iterator")]
    pub iterators: Vec<IteratorDef>,
    #[serde(default, rename = "enum")]
    pub enums: Vec<EnumDef>,
    #[serde(default, rename = "value")]
    pub values: Vec<ValueDef>,
    #[serde(default, rename = "modifier", skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<ModifierDef>,
    /// Editor labels for entries defined in other files (§4.9).
    #[serde(default, rename = "label", skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<LabelDef>,
    /// Enum values with scopes (§4.10).
    #[serde(default, rename = "object", skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<ObjectDef>,
}

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("{path}: {source}")]
    Toml {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

/// `add_political_power` → `addPoliticalPower`.
pub fn camel_case(game_name: &str) -> String {
    let mut out = String::with_capacity(game_name.len());
    let mut upper = false;
    for c in game_name.chars() {
        if c == '_' {
            upper = !out.is_empty();
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// Replaces entries of `base` that have the same key as an entry of `over`,
/// keeps the rest, appends new ones.
fn merge<T, K: PartialEq>(base: Vec<T>, over: Vec<T>, key: impl Fn(&T) -> K) -> Vec<T> {
    let mut out: Vec<T> = base
        .into_iter()
        .filter(|b| !over.iter().any(|o| key(o) == key(b)))
        .collect();
    out.extend(over);
    out
}

impl PackData {
    pub fn from_toml(text: &str) -> Result<PackData, toml::de::Error> {
        let mut data: PackData = toml::from_str(text)?;
        for call in data.effects.iter_mut().chain(data.triggers.iter_mut()) {
            if call.march_name.is_empty() {
                call.march_name = camel_case(&call.game_name);
            }
        }
        for v in &mut data.values {
            if v.march_name.is_empty() {
                v.march_name = camel_case(&v.game_name);
            }
        }
        for m in &mut data.modifiers {
            if m.march_name.is_empty() {
                m.march_name = camel_case(&m.game_name);
            }
        }
        for o in &mut data.objects {
            if o.name.is_empty() {
                o.name = camel_case(&o.game_name);
            }
        }
        data.apply_labels();
        data.apply_objects();
        Ok(data)
    }

    /// Loads and merges every `*.toml` in `dir`, in file-name order.
    pub fn load_dir(dir: &Path) -> Result<PackData, PackError> {
        let io = |source| PackError::Io {
            path: dir.to_owned(),
            source,
        };
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(io)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        files.sort();
        let mut data = PackData::default();
        for path in files {
            let text = std::fs::read_to_string(&path).map_err(|source| PackError::Io {
                path: path.clone(),
                source,
            })?;
            let part =
                PackData::from_toml(&text).map_err(|source| PackError::Toml { path, source })?;
            data = data.overlay(part);
        }
        Ok(data)
    }

    /// `over` wins for entries with the same key; everything else is kept.
    pub fn overlay(self, over: PackData) -> PackData {
        let mut out = PackData {
            scopes: merge(self.scopes, over.scopes, |s| s.name.clone()),
            effects: merge(self.effects, over.effects, |e| e.game_name.clone()),
            triggers: merge(self.triggers, over.triggers, |t| t.game_name.clone()),
            properties: merge(self.properties, over.properties, |p| {
                (p.scope.clone(), p.name.clone())
            }),
            links: merge(self.links, over.links, |l| {
                (l.from_scope.clone(), l.march_name.clone())
            }),
            iterators: merge(self.iterators, over.iterators, |i| {
                (i.from_scope.clone(), i.march_name.clone())
            }),
            enums: merge(self.enums, over.enums, |e| e.name.clone()),
            values: merge(self.values, over.values, |v| v.game_name.clone()),
            modifiers: merge(self.modifiers, over.modifiers, |m| m.game_name.clone()),
            labels: merge(self.labels, over.labels, LabelDef::key),
            objects: merge(self.objects, over.objects, |o| {
                (o.enum_name.clone(), o.game_name.clone())
            }),
        };
        out.apply_labels();
        out.apply_objects();
        out
    }

    /// Makes every `[[object]]` a value of its enum (§4.10), creating the
    /// enum when missing. Run after every merge.
    pub fn apply_objects(&mut self) {
        for o in &self.objects {
            let i = match self.enums.iter().position(|e| e.name == o.enum_name) {
                Some(i) => i,
                None => {
                    self.enums.push(EnumDef {
                        name: o.enum_name.clone(),
                        values: Vec::new(),
                        objects: None,
                        objects_with: None,
                        declared: None,
                        ints: false,
                    });
                    self.enums.len() - 1
                }
            };
            let values = &mut self.enums[i].values;
            if !values.iter().any(|(_, game)| *game == o.game_name) {
                values.push((o.name.clone(), o.game_name.clone()));
            }
        }
    }

    /// The scopes of the `[[object]]` of enum `enum_name` whose game name
    /// is `game_name` (§4.10).
    pub fn object_scopes(&self, enum_name: &str, game_name: &str) -> Option<ObjectScopes> {
        let o = self
            .objects
            .iter()
            .find(|o| o.enum_name == enum_name && o.game_name == game_name)?;
        Some(ObjectScopes {
            this: o.this.clone(),
            root: o.root.clone(),
            from: o.from.clone(),
            from_from: o.from_from.clone(),
            aliases: o.aliases.clone(),
        })
    }

    /// Copies `[[label]]` entries into the entries they name, where those
    /// have no label/group of their own (§4.9). Run after every merge.
    pub fn apply_labels(&mut self) {
        for l in &self.labels {
            let calls = l
                .effect
                .as_ref()
                .map(|n| (&mut self.effects, n))
                .into_iter()
                .chain(l.trigger.as_ref().map(|n| (&mut self.triggers, n)));
            for (list, name) in calls {
                for c in list.iter_mut().filter(|c| &c.game_name == name) {
                    fill(&mut c.label, &l.label);
                    fill(&mut c.group, &l.group);
                    fill_params(&mut c.params, &l.params);
                }
            }
            if let Some(name) = &l.property {
                for p in self
                    .properties
                    .iter_mut()
                    .filter(|p| &p.name == name && l.scope.as_ref().is_none_or(|s| s == &p.scope))
                {
                    fill(&mut p.label, &l.label);
                    fill(&mut p.group, &l.group);
                }
            }
            if let Some(name) = &l.link {
                for x in self.links.iter_mut().filter(|x| &x.march_name == name) {
                    fill(&mut x.label, &l.label);
                }
            }
            if let Some(name) = &l.iterator {
                for x in self.iterators.iter_mut().filter(|x| &x.march_name == name) {
                    fill(&mut x.label, &l.label);
                }
            }
        }
    }

    pub fn effect(&self, game_name: &str) -> Option<&EffectDef> {
        self.effects.iter().find(|e| e.game_name == game_name)
    }

    pub fn trigger(&self, game_name: &str) -> Option<&TriggerDef> {
        self.triggers.iter().find(|t| t.game_name == game_name)
    }

    pub fn modifier(&self, game_name: &str) -> Option<&ModifierDef> {
        self.modifiers.iter().find(|m| m.game_name == game_name)
    }

    pub fn value(&self, game_name: &str) -> Option<&ValueDef> {
        self.values.iter().find(|v| v.game_name == game_name)
    }

    pub fn property(&self, scope: &str, name: &str) -> Option<&PropertyDef> {
        self.properties
            .iter()
            .find(|p| p.scope == scope && p.name == name)
    }
}
