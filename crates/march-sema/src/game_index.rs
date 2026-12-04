//! The game's objects (`CheckInput::game`) indexed once per check: by kind
//! and id, scope kinds by id and objects by their MARCH name. Compile-time
//! code reads them in loops (`for (s in states where (s.owner == BEL))`),
//! so every lookup here is a hash lookup, never a scan or a copy.

use march_gamepack::{GameData, GameObject, data::PackData};
use std::collections::{HashMap, HashSet};

pub(crate) struct GameIndex<'a> {
    /// Objects of each kind in game order (`states` lists them).
    lists: HashMap<&'a str, &'a [GameObject]>,
    /// kind → id → object.
    by_id: HashMap<&'a str, HashMap<&'a str, &'a GameObject>>,
    /// id → the first kind (in `GameData::objects` order) that is a scope
    /// type and has an object with that id.
    scope_of: HashMap<&'a str, &'a str>,
    /// `march_name` property → (kind, id) of every object with it.
    named: HashMap<&'a str, Vec<(&'a str, &'a str)>>,
    /// Kinds with at least one object of the game itself (not only the
    /// mod's numbered objects, prop [`crate::MOD_OBJECT`]).
    game_kinds: HashSet<&'a str>,
}

impl<'a> GameIndex<'a> {
    pub fn new(game: &'a GameData, data: &PackData) -> GameIndex<'a> {
        let is_scope = |kind: &str| data.scopes.iter().any(|s| s.name == kind);
        let mut index = GameIndex {
            lists: HashMap::new(),
            by_id: HashMap::new(),
            scope_of: HashMap::new(),
            named: HashMap::new(),
            game_kinds: HashSet::new(),
        };
        for (kind, objs) in &game.objects {
            let kind = kind.as_str();
            index.lists.insert(kind, objs);
            let ids = index.by_id.entry(kind).or_default();
            let scope = is_scope(kind);
            if objs
                .iter()
                .any(|o| !o.props.contains_key(crate::MOD_OBJECT))
            {
                index.game_kinds.insert(kind);
            }
            for o in objs {
                // The first object with an id wins, like a front-to-back search.
                ids.entry(o.id.as_str()).or_insert(o);
                if scope {
                    index.scope_of.entry(o.id.as_str()).or_insert(kind);
                }
                if let Some(name) = o.props.get("march_name") {
                    index
                        .named
                        .entry(name.as_str())
                        .or_default()
                        .push((kind, o.id.as_str()));
                }
            }
        }
        index
    }

    /// All objects of `kind`, in game order (empty when the game has none).
    pub fn list(&self, kind: &str) -> &'a [GameObject] {
        self.lists.get(kind).copied().unwrap_or_default()
    }

    /// The game has objects of `kind` (else `kind` is unchecked: degraded
    /// mode). The mod's numbered objects alone do not count.
    pub fn has_kind(&self, kind: &str) -> bool {
        self.game_kinds.contains(kind)
    }

    pub fn get(&self, kind: &str, id: &str) -> Option<&'a GameObject> {
        self.by_id.get(kind)?.get(id).copied()
    }

    /// The scope kind of the object with id `id`, if any scope type has one.
    pub fn scope_of(&self, id: &str) -> Option<&'a str> {
        self.scope_of.get(id).copied()
    }

    /// (kind, id) of the objects whose `march_name` is `name`.
    pub fn named(&self, name: &str) -> &[(&'a str, &'a str)] {
        self.named.get(name).map(Vec::as_slice).unwrap_or_default()
    }
}

/// A checker's index: its own, or one shared by several evaluations
/// ([`crate::filter::GameQuery`]).
// One per checker, never in a collection: the size difference is harmless.
#[allow(clippy::large_enum_variant)]
pub(crate) enum GameIndexRef<'a> {
    Owned(GameIndex<'a>),
    Shared(&'a GameIndex<'a>),
}

impl<'a> std::ops::Deref for GameIndexRef<'a> {
    type Target = GameIndex<'a>;

    fn deref(&self) -> &GameIndex<'a> {
        match self {
            GameIndexRef::Owned(i) => i,
            GameIndexRef::Shared(i) => i,
        }
    }
}
