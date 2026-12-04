//! Numbered mod objects (contract 2 §5): each declaration of a construct
//! that `adds object <Kind> numbered` becomes a game object of `<Kind>`
//! (a mod's new state), numbered gap-free after the game's own: the
//! highest numeric id of `<Kind>` in the build's game data plus the
//! declaration's place in `march.ids.toml`'s `[numbered]` list
//! ([`IdRegistry::numbered`]). The objects are added to the game data
//! before checking, so the declaration's name (its `march_name`), its
//! number (`State(1082)`) and compile-time lists (`states`) see it like
//! one of the game's.
//!
//! Which declarations are active (`@if`, `@debugOnly`) is decided by a
//! first checker that only builds the schemas and modules; a program
//! without any such declaration is checked once, as before.

use crate::attrs::{find_attr, path_arg, plain_text};
use crate::checker::Checker;
use crate::items::WorkKind;
use crate::{CheckInput, CheckOutput};
use march_diagnostics::Span;
use march_gamepack::{GameData, GameObject, GamePack};
use march_project::ids::{IdRegistry, NumberedObject};
use march_syntax::ast::{
    BodyEntryKind, DeclName, ExprKind, GenericDecl, Item, ItemKind, SchemaEntryKind,
};
use std::collections::{BTreeMap, HashSet};

/// Prop of an added object: it is the mod's, not the game's
/// ([`crate::game_index::GameIndex::has_kind`] ignores such objects).
pub const MOD_OBJECT: &str = "mod_object";

/// One numbered declaration, before numbering.
pub(crate) struct Planned {
    /// Active in this build (`@if`, `@debugOnly`): only active ones are
    /// numbered, but every one keeps its place in the list.
    pub active: bool,
    pub kind: String,
    pub key: String,
    pub name: String,
    /// Its display name (a plain `name = "…"` field), else `name`.
    pub display: String,
    /// `@renamedFrom`: the old key.
    pub renamed_from: Option<String>,
    /// Plain top-level values (`owner = BEL`, `manpower = 5`), by field.
    pub values: BTreeMap<String, String>,
    pub span: Span,
}

/// The props of the game object a numbered declaration adds:
/// `march_name` (its MARCH name) and [`MOD_OBJECT`]. Lowering hooks get
/// the same props in `BuildContext::objects` (`march_driver`).
pub fn numbered_props(o: &NumberedObject) -> BTreeMap<String, String> {
    let mut props = o.props.clone();
    props.insert("march_name".to_owned(), o.name.clone());
    props.insert(MOD_OBJECT.to_owned(), "yes".to_owned());
    props
}

fn game_object(o: &NumberedObject) -> GameObject {
    GameObject {
        id: o.number.to_string(),
        name: o.display.clone(),
        props: numbered_props(o),
    }
}

/// Construct keywords whose schema adds numbered objects (read from the
/// pack's `lib/` syntax, a quick test before any checking).
fn numbered_keywords(input: &CheckInput) -> HashSet<&str> {
    fn walk<'a>(items: &'a [Item], out: &mut HashSet<&'a str>) {
        for item in items {
            match &item.kind {
                ItemKind::Construct(c)
                    if c.entries.iter().any(|e| {
                        matches!(e.kind, SchemaEntryKind::AddsObject { numbered: true, .. })
                    }) =>
                {
                    out.insert(c.keyword.text.as_str());
                }
                ItemKind::CondGroup(g) => walk(&g.contents, out),
                _ => {}
            }
        }
    }
    let mut out = HashSet::new();
    for f in &input.pack_lib {
        walk(&f.ast.items, &mut out);
    }
    out
}

/// Whether any file declares one of `keywords` at top level.
fn declares_any(input: &CheckInput, keywords: &HashSet<&str>) -> bool {
    fn walk(items: &[Item], keywords: &HashSet<&str>) -> bool {
        items.iter().any(|item| match &item.kind {
            ItemKind::Declaration(g) => !g.extend && keywords.contains(g.keyword.text.as_str()),
            ItemKind::CondGroup(g) => walk(&g.contents, keywords),
            _ => false,
        })
    }
    input.files.iter().any(|f| walk(&f.ast.items, keywords))
}

/// A plain-string `name = "…"` field of a declaration.
fn display_name(g: &GenericDecl) -> Option<String> {
    g.body.iter().flatten().find_map(|e| match &e.kind {
        BodyEntryKind::Field { key, value } if key.text == "name" => match &value.kind {
            ExprKind::Str(s) => plain_text(s),
            _ => None,
        },
        _ => None,
    })
}

/// The plain top-level `key = value` fields of a declaration whose value
/// is a name, a whole number or plain text (`owner = BEL`), by key.
fn plain_values(g: &GenericDecl) -> BTreeMap<String, String> {
    g.body
        .iter()
        .flatten()
        .filter_map(|e| match &e.kind {
            BodyEntryKind::Field { key, value } => {
                let v = match &value.kind {
                    ExprKind::Path(p) if p.len() == 1 => Some(p[0].text.clone()),
                    ExprKind::Int(n) => Some(n.to_string()),
                    ExprKind::Str(s) => plain_text(s),
                    _ => None,
                }?;
                Some((key.text.clone(), v))
            }
            _ => None,
        })
        .collect()
}

impl<'a> Checker<'a> {
    /// The top-level declarations of numbered constructs, active or not,
    /// in source order (module order, then position). Runs the phases that decide
    /// what is active (schemas, modules, imports); its diagnostics are not
    /// kept (the real check reports them).
    pub(crate) fn numbered_plan(&mut self) -> Vec<Planned> {
        self.build_schemas();
        self.collect_modules();
        self.resolve_imports();
        let work = std::mem::take(&mut self.work);
        let mut out = Vec::new();
        for w in &work {
            let WorkKind::Decl(g) = &w.kind else {
                continue;
            };
            if g.extend {
                continue;
            }
            let Some(info) = self.resolve_construct(&g.keyword.text) else {
                continue;
            };
            let Some(kind) = info.adds_numbered.clone() else {
                continue;
            };
            let Some(DeclName::Ident(name)) = &g.name else {
                continue;
            };
            let active = self.conds_active(&w.conds);
            let path = self.modules[w.module].path.clone();
            let renamed_from = find_attr(w.attrs, "renamedFrom")
                .and_then(path_arg)
                .map(|old| match old.len() {
                    1 => format!("{path}::{}", old[0]),
                    n => format!("{}::{}", old[..n - 1].join("."), old[n - 1]),
                });
            out.push(Planned {
                active,
                kind,
                key: format!("{path}::{}", name.text),
                name: name.text.clone(),
                display: display_name(g).unwrap_or_else(|| name.text.clone()),
                renamed_from,
                values: plain_values(g),
                span: name.span,
            });
        }
        self.work = work;
        out
    }
}

/// Numbers the planned declarations: per kind, `ids`' list is updated
/// (renames first) and each key gets the game's highest id of that kind
/// plus its place. A key declared twice is numbered once (the check
/// reports the duplicate).
fn assign(ids: &mut IdRegistry, game: &GameData, planned: &[Planned]) -> Vec<NumberedObject> {
    let mut by_kind: BTreeMap<&str, Vec<&Planned>> = BTreeMap::new();
    for p in planned {
        by_kind.entry(p.kind.as_str()).or_default().push(p);
    }
    let mut out = Vec::new();
    for (kind, decls) in by_kind {
        for p in &decls {
            if let Some(old) = &p.renamed_from {
                ids.rename_numbered(kind, old, &p.key);
            }
        }
        let mut keys: Vec<String> = Vec::new();
        for p in &decls {
            if !keys.contains(&p.key) {
                keys.push(p.key.clone());
            }
        }
        // Places in the list, counting only the keys active in this build
        // (an inactive one keeps its place for the builds where it is).
        let active: HashSet<&str> = decls
            .iter()
            .filter(|p| p.active)
            .map(|p| p.key.as_str())
            .collect();
        let mut rank = 0;
        let places: BTreeMap<String, u32> = ids
            .numbered(kind, &keys)
            .into_iter()
            .filter(|(k, _)| active.contains(k.as_str()))
            .map(|(k, _)| {
                rank += 1;
                (k, rank)
            })
            .collect();
        let base = game.objects.get(kind).and_then(|objs| {
            objs.iter()
                .filter(|o| !o.props.contains_key(MOD_OBJECT))
                .filter_map(|o| o.id.parse::<u32>().ok())
                .max()
        });
        // Prop names the game's objects of this kind use: only those of a
        // declaration's values become props.
        let prop_names: HashSet<&str> = game
            .objects
            .get(kind)
            .into_iter()
            .flatten()
            .filter(|o| !o.props.contains_key(MOD_OBJECT))
            .flat_map(|o| o.props.keys().map(String::as_str))
            .collect();
        let mut seen = HashSet::new();
        for p in decls {
            if !p.active || !seen.insert(p.key.as_str()) {
                continue;
            }
            let place = places.get(&p.key).copied().unwrap_or_default();
            out.push(NumberedObject {
                kind: kind.to_owned(),
                key: p.key.clone(),
                name: p.name.clone(),
                display: p.display.clone(),
                number: base.unwrap_or(0) + place,
                props: p
                    .values
                    .iter()
                    .filter(|(k, _)| prop_names.contains(k.as_str()))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
                span: p.span,
                degraded: base.is_none(),
            });
        }
    }
    out
}

/// [`crate::check`]'s work: numbers the program's numbered declarations,
/// adds them to the game data and checks with it.
///
/// Then the pack may change the game data after the program's
/// declarations ([`GamePack::game_after_declarations`]: a mod's new
/// states and moved provinces); if it does, the program is checked again
/// with that data, so compile-time reads (`Province(6446).state`) see it.
pub(crate) fn check(input: &CheckInput, pack: &dyn GamePack) -> CheckOutput {
    let keywords = numbered_keywords(input);
    let planned = if keywords.is_empty() || !declares_any(input, &keywords) {
        Vec::new()
    } else {
        Checker::new(input, pack).numbered_plan()
    };
    if !planned.iter().any(|p| p.active) {
        let out = Checker::new(input, pack).run();
        return after_declarations(input, pack, &input.game, &input.ids, Vec::new(), out);
    }
    let mut ids = input.ids.clone();
    let numbered = assign(&mut ids, &input.game, &planned);
    let game = with_numbered(&input.game, &numbered);
    let mut checker = Checker::with_game(input, pack, &game);
    checker.ids = ids.clone();
    checker.numbered = numbered.clone();
    let out = checker.run();
    after_declarations(input, pack, &game, &ids, numbered, out)
}

/// [`check`]'s second pass: `out` (checked with `game`, `ids` and
/// `numbered`), or the program checked again with the game data the pack
/// gives after its declarations.
fn after_declarations(
    input: &CheckInput,
    pack: &dyn GamePack,
    game: &GameData,
    ids: &IdRegistry,
    numbered: Vec<NumberedObject>,
    out: CheckOutput,
) -> CheckOutput {
    let decls: Vec<&march_ir::ir::IrDecl> = out
        .items
        .iter()
        .filter_map(|i| match i {
            march_codegen::Item::Decl { decl, .. } => Some(decl),
            _ => None,
        })
        .collect();
    let Some(after) = pack.game_after_declarations(game, &decls) else {
        return out;
    };
    let mut checker = Checker::with_game(input, pack, &after);
    checker.ids = ids.clone();
    checker.numbered = numbered;
    let mut out = checker.run();
    out.game = Some(std::sync::Arc::new(after));
    out
}

/// `game` with the numbered mod objects of a check
/// ([`crate::CheckOutput::numbered`]) added, as the checker saw it (for
/// editors: completion and hover know a new state by name and number).
pub fn with_numbered(game: &GameData, numbered: &[NumberedObject]) -> GameData {
    let mut game = game.clone();
    for o in numbered {
        game.objects
            .entry(o.kind.clone())
            .or_default()
            .push(game_object(o));
    }
    game
}
