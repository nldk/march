//! The traits a role may take, for the trait picker.
//!
//! A role's traits field has a list type (`traits: List<UnitLeaderTrait>`);
//! its element enum says where the values come from: the pack's own enum
//! values, the installed game's objects of that kind (`GameData`), and the
//! mod's own declarations of constructs that define that kind. Game objects
//! may carry a `roles` property (space-separated role construct keywords,
//! set by the pack): a trait is offered only for the roles it lists, so a
//! navy trait is never offered to a corps commander. Without it a trait is
//! offered for every role whose field takes its kind.

use march_gamepack::GameData;
use march_gamepack::data::PackData;
use march_ir::construct::ConstructSchema;
use march_ir::types::Type;

/// Where a trait comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraitSource {
    /// The installed game (or the pack's own enum values).
    Game,
    /// A declaration in the mod.
    Mod,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitOption {
    /// As written in MARCH (`career_officer`).
    pub id: String,
    /// Display name (`Career Officer`).
    pub name: String,
    pub source: TraitSource,
}

/// A trait the mod declares: its name, the kind its construct defines
/// (`LeaderTrait`), and the roles it is for (empty: every role of that
/// kind).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModTrait {
    pub name: String,
    pub kind: String,
    pub roles: Vec<String>,
}

/// The element enum of a role's trait list field (`traits:
/// List<LeaderTrait>` → `LeaderTrait`).
pub fn trait_kind(schema: &ConstructSchema, field: &str) -> Option<String> {
    let f = schema.fields.iter().find(|f| f.name == field)?;
    match &f.ty {
        Type::List(inner) => match inner.as_ref() {
            Type::Enum(e) | Type::Ref(e) => Some(e.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// `game_case_id` → `Game case id`, for traits without a localised name.
pub fn humanize_id(id: &str) -> String {
    let mut out = String::new();
    for (i, w) in id.split('_').filter(|w| !w.is_empty()).enumerate() {
        if i > 0 {
            out.push(' ');
            out.push_str(w);
        } else {
            let mut c = w.chars();
            if let Some(f) = c.next() {
                out.extend(f.to_uppercase());
                out.push_str(c.as_str());
            }
        }
    }
    out
}

fn for_role(roles: Option<&String>, role: &str) -> bool {
    roles.is_none_or(|r| r.split_whitespace().any(|x| x == role))
}

/// The traits role construct `role` may take from enum `kind`: pack enum
/// values, game objects whose `roles` include `role` (or have none), then
/// the mod's traits of that kind; sorted by name, mod traits first.
pub fn trait_options(
    role: &str,
    kind: &str,
    data: &PackData,
    game: Option<&GameData>,
    mod_traits: &[ModTrait],
) -> Vec<TraitOption> {
    let mut game_opts: Vec<TraitOption> = Vec::new();
    if let Some(e) = data.enums.iter().find(|e| e.name == kind) {
        game_opts.extend(e.values.iter().map(|(march, _)| TraitOption {
            id: march.clone(),
            name: humanize_id(march),
            source: TraitSource::Game,
        }));
        if let (Some(objects), Some(game)) = (&e.objects, game)
            && let Some(list) = game.objects.get(objects)
        {
            game_opts.extend(
                list.iter()
                    .filter(|o| for_role(o.props.get("roles"), role))
                    .map(|o| TraitOption {
                        id: o.id.clone(),
                        name: if o.name.is_empty() || o.name == o.id {
                            humanize_id(&o.id)
                        } else {
                            o.name.clone()
                        },
                        source: TraitSource::Game,
                    }),
            );
        }
    }
    let mut mods: Vec<TraitOption> = mod_traits
        .iter()
        .filter(|t| t.kind == kind && (t.roles.is_empty() || t.roles.iter().any(|r| r == role)))
        .map(|t| TraitOption {
            id: t.name.clone(),
            name: humanize_id(&t.name),
            source: TraitSource::Mod,
        })
        .collect();
    let key = |o: &TraitOption| (o.name.to_lowercase(), o.id.clone());
    mods.sort_by_key(key);
    game_opts.sort_by_key(key);
    game_opts.dedup_by(|a, b| a.id == b.id);
    game_opts.retain(|g| !mods.iter().any(|m| m.id == g.id));
    mods.extend(game_opts);
    mods
}

/// The display name of trait `id` among `options` (else from the id).
pub fn trait_name(options: &[TraitOption], id: &str) -> String {
    options
        .iter()
        .find(|o| o.id == id)
        .map_or_else(|| humanize_id(id), |o| o.name.clone())
}
