//! How a pick is written into MARCH source: `State(6) // Flanders`.
//!
//! The map picker knows the names of what was picked; the views that asked
//! for the pick write the code. While the picker runs a request's `on_pick`
//! it makes the names available through [`with_names`], so
//! [`Picked::to_march`] can add them as comments:
//!
//! - one value that ends the line: `State(6) // Flanders`
//! - one value inside a line: `State(6) /* Flanders */`
//! - a list: `[State(6) /* Flanders */, State(34) /* Wallonia */]`
//!
//! Provinces are named after their state: `Province(1234) // Flanders,
//! province 1234`. Countries are bare tags: `BEL // Belgium`. Without names
//! (no game data, or outside `on_pick`) the values have no comment.

use crate::Picked;
use std::cell::RefCell;
use std::collections::HashMap;

/// One picked thing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PickedItem {
    State(u32),
    Province(u32),
    Country(String),
}

impl PickedItem {
    /// The MARCH value: `State(6)`, `Province(1234)`, `BEL`.
    pub fn value(&self) -> String {
        match self {
            PickedItem::State(id) => format!("State({id})"),
            PickedItem::Province(id) => format!("Province({id})"),
            PickedItem::Country(tag) => tag.clone(),
        }
    }
}

impl Picked {
    /// The single items of the pick, in order.
    pub fn items(&self) -> Vec<PickedItem> {
        match self {
            Picked::State(id) => vec![PickedItem::State(*id)],
            Picked::Province(id) => vec![PickedItem::Province(*id)],
            Picked::Country(tag) => vec![PickedItem::Country(tag.clone())],
            Picked::States(ids) => ids.iter().map(|&i| PickedItem::State(i)).collect(),
            Picked::Provinces(ids) => ids.iter().map(|&i| PickedItem::Province(i)).collect(),
            Picked::Countries(tags) => tags.iter().cloned().map(PickedItem::Country).collect(),
        }
    }

    pub fn is_list(&self) -> bool {
        matches!(
            self,
            Picked::States(_) | Picked::Provinces(_) | Picked::Countries(_)
        )
    }

    /// The pick as MARCH source with name comments (see the module docs).
    /// `ends_line`: nothing follows the value on its line, so a single
    /// value may take a `//` comment.
    pub fn to_march(&self, ends_line: bool) -> String {
        if self.is_list() {
            let parts: Vec<String> = self
                .items()
                .iter()
                .map(|i| with_comment(i, false))
                .collect();
            return format!("[{}]", parts.join(", "));
        }
        self.items()
            .first()
            .map(|i| with_comment(i, ends_line))
            .unwrap_or_default()
    }

    /// The pick as MARCH source without comments: `State(6)`, `[BEL, HOL]`.
    pub fn to_march_plain(&self) -> String {
        let values: Vec<String> = self.items().iter().map(PickedItem::value).collect();
        if self.is_list() {
            format!("[{}]", values.join(", "))
        } else {
            values.into_iter().next().unwrap_or_default()
        }
    }
}

fn with_comment(item: &PickedItem, ends_line: bool) -> String {
    let value = item.value();
    match name_of(item) {
        Some(name) if ends_line => format!("{value} // {}", clean_line(&name)),
        Some(name) => format!("{value} /* {} */", clean_block(&name)),
        None => value,
    }
}

/// Names cannot break out of their comment or the line.
fn clean_line(name: &str) -> String {
    name.replace(['\n', '\r'], " ").trim().to_owned()
}

fn clean_block(name: &str) -> String {
    clean_line(name).replace("*/", "* /").replace("/*", "/ *")
}

/// Display names of picked things.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickNames {
    /// State id → name (`Flanders`).
    pub states: HashMap<u32, String>,
    /// Province id → name (`Flanders, province 1234`).
    pub provinces: HashMap<u32, String>,
    /// Tag → name (`Belgium`).
    pub countries: HashMap<String, String>,
}

impl PickNames {
    pub fn get(&self, item: &PickedItem) -> Option<&str> {
        match item {
            PickedItem::State(id) => self.states.get(id),
            PickedItem::Province(id) => self.provinces.get(id),
            PickedItem::Country(tag) => self.countries.get(tag),
        }
        .map(String::as_str)
        .filter(|n| !n.trim().is_empty())
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty() && self.provinces.is_empty() && self.countries.is_empty()
    }
}

thread_local! {
    static NAMES: RefCell<Vec<PickNames>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with `names` available to [`name_of`] and [`Picked::to_march`]
/// (the picker wraps each `on_pick` call in this).
pub fn with_names<R>(names: &PickNames, f: impl FnOnce() -> R) -> R {
    struct Pop;
    impl Drop for Pop {
        fn drop(&mut self) {
            NAMES.with(|n| n.borrow_mut().pop());
        }
    }
    NAMES.with(|n| n.borrow_mut().push(names.clone()));
    let _pop = Pop;
    f()
}

/// The name of a picked thing, while inside [`with_names`].
pub fn name_of(item: &PickedItem) -> Option<String> {
    NAMES.with(|n| {
        n.borrow()
            .last()
            .and_then(|names| names.get(item).map(str::to_owned))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> PickNames {
        let mut n = PickNames::default();
        n.states.insert(6, "Flanders".into());
        n.states.insert(34, "Wallonia".into());
        n.provinces.insert(1234, "Flanders, province 1234".into());
        n.countries.insert("BEL".into(), "Belgium".into());
        n
    }

    #[test]
    fn single_state_ends_line_uses_line_comment() {
        let s = with_names(&names(), || Picked::State(6).to_march(true));
        assert_eq!(s, "State(6) // Flanders");
        let p = with_names(&names(), || Picked::Province(1234).to_march(true));
        assert_eq!(p, "Province(1234) // Flanders, province 1234");
        let c = with_names(&names(), || Picked::Country("BEL".into()).to_march(true));
        assert_eq!(c, "BEL // Belgium");
    }

    #[test]
    fn mid_line_uses_block_comment() {
        let s = with_names(&names(), || Picked::State(6).to_march(false));
        assert_eq!(s, "State(6) /* Flanders */");
    }

    #[test]
    fn list_uses_block_comments() {
        let s = with_names(&names(), || Picked::States(vec![6, 34, 99]).to_march(true));
        assert_eq!(
            s,
            "[State(6) /* Flanders */, State(34) /* Wallonia */, State(99)]"
        );
        assert_eq!(Picked::Countries(vec![]).to_march(true), "[]");
    }

    #[test]
    fn no_names_no_comment() {
        assert_eq!(Picked::State(6).to_march(true), "State(6)");
        assert_eq!(
            Picked::Countries(vec!["BEL".into(), "HOL".into()]).to_march(false),
            "[BEL, HOL]"
        );
        // Names are gone after `with_names`.
        with_names(&names(), || ());
        assert_eq!(name_of(&PickedItem::State(6)), None);
    }

    #[test]
    fn comment_terminator_in_name_is_escaped() {
        let mut n = PickNames::default();
        n.states.insert(1, "Evil */ x\nname".into());
        let s = with_names(&n, || Picked::State(1).to_march(false));
        assert_eq!(s, "State(1) /* Evil * / x name */");
        let s = with_names(&n, || Picked::State(1).to_march(true));
        assert_eq!(s, "State(1) // Evil */ x name");
    }
}
