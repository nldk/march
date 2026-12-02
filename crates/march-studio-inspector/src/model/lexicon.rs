//! Which MARCH names the pack data knows, for deciding what becomes a row,
//! and their editor labels.

use march_gamepack::data::{CallDef, PackData, PropertyDef, Sugar};
use std::collections::HashSet;

/// Names known to the pack, independent of scope.
#[derive(Debug, Default, Clone)]
pub struct Lexicon {
    properties: HashSet<String>,
    bool_properties: HashSet<String>,
    effects: HashSet<String>,
    triggers: HashSet<String>,
    values: HashSet<String>,
    iterators: HashSet<String>,
    modifiers: HashSet<String>,
    /// Links to other scopes (`owner`, `controller`, `capital`).
    links: HashSet<String>,
}

impl Lexicon {
    pub fn new(data: &PackData) -> Lexicon {
        Lexicon {
            properties: data.properties.iter().map(|p| p.name.clone()).collect(),
            bool_properties: data
                .properties
                .iter()
                .filter(|p| p.kinds.contains(&Sugar::BoolProperty))
                .map(|p| p.name.clone())
                .collect(),
            effects: data.effects.iter().map(|e| e.march_name.clone()).collect(),
            triggers: data.triggers.iter().map(|t| t.march_name.clone()).collect(),
            values: data.values.iter().map(|v| v.march_name.clone()).collect(),
            iterators: data
                .iterators
                .iter()
                .map(|i| i.march_name.clone())
                .collect(),
            modifiers: data
                .modifiers
                .iter()
                .map(|m| m.march_name.clone())
                .collect(),
            links: data.links.iter().map(|l| l.march_name.clone()).collect(),
        }
    }
    pub fn is_property(&self, n: &str) -> bool {
        self.properties.contains(n)
    }
    pub fn is_bool_property(&self, n: &str) -> bool {
        self.bool_properties.contains(n)
    }
    /// A property or game value: readable in a comparison.
    pub fn is_readable(&self, n: &str) -> bool {
        self.properties.contains(n) || self.values.contains(n)
    }
    /// A scope word: `root`, `from`, `prev`, `this`, or a link
    /// (`controller`, `owner`).
    pub fn is_scope_word(&self, n: &str) -> bool {
        matches!(n, "root" | "from" | "prev" | "this") || self.links.contains(n)
    }
    pub fn is_effect(&self, n: &str) -> bool {
        self.effects.contains(n)
    }
    pub fn is_trigger(&self, n: &str) -> bool {
        self.triggers.contains(n)
    }
    pub fn is_iterator(&self, n: &str) -> bool {
        self.iterators.contains(n)
    }
    pub fn is_modifier(&self, n: &str) -> bool {
        self.modifiers.contains(n)
    }
}

/// Splits `camelCase` into lower-case words: `civilianFactories` →
/// "civilian factories" (fallback label).
pub fn humanize(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
        }
        if c == '_' {
            out.push(' ');
        } else {
            out.extend(c.to_lowercase());
        }
    }
    let mut chars = out.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().chain(chars).collect(),
        None => out,
    }
}

/// The property `name` in `scope` (any scope when unknown).
pub fn property<'a>(
    data: &'a PackData,
    scope: Option<&str>,
    name: &str,
) -> Option<&'a PropertyDef> {
    scope
        .and_then(|s| data.property(s, name))
        .or_else(|| data.properties.iter().find(|p| p.name == name))
}

/// Effects or triggers called `march_name` that fit `scope`.
pub fn calls<'a>(list: &'a [CallDef], scope: Option<&str>, march_name: &str) -> Vec<&'a CallDef> {
    let all: Vec<&CallDef> = list.iter().filter(|c| c.march_name == march_name).collect();
    let fit: Vec<&CallDef> = all
        .iter()
        .copied()
        .filter(|c| scope.is_none_or(|s| c.scopes.is_empty() || c.scopes.iter().any(|x| x == s)))
        .collect();
    if fit.is_empty() { all } else { fit }
}

/// The editor label of a property.
pub fn property_label(p: &PropertyDef) -> String {
    p.label.clone().unwrap_or_else(|| humanize(&p.name))
}

/// The editor label of an effect or trigger.
pub fn call_label(c: &CallDef) -> String {
    c.label.clone().unwrap_or_else(|| humanize(&c.march_name))
}

/// The scope a link or iterator leads to from `scope`.
pub fn link_target(data: &PackData, scope: Option<&str>, name: &str) -> Option<String> {
    data.links
        .iter()
        .find(|l| l.march_name == name && scope.is_none_or(|s| l.from_scope == s))
        .map(|l| l.to_scope.clone())
        .or_else(|| {
            data.scopes
                .iter()
                .find(|s| s.bare_literal)
                .filter(|_| {
                    name.chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                })
                .map(|s| s.name.clone())
        })
}

/// The label of a link (`capital` → "Capital state").
pub fn link_label(data: &PackData, name: &str) -> String {
    data.links
        .iter()
        .find(|l| l.march_name == name)
        .and_then(|l| l.label.clone())
        .unwrap_or_else(|| {
            if name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            {
                name.to_owned()
            } else {
                humanize(name)
            }
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn humanize_camel_case() {
        assert_eq!(super::humanize("civilianFactories"), "Civilian factories");
        assert_eq!(super::humanize("atWar"), "At war");
    }
}
