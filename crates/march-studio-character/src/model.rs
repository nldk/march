//! One character read from its document's current text, through the
//! Inspector's [`Doc`] (which knows that `advisor { … }` inside a character
//! is a role, an unnamed child declaration). Read fresh every frame, so it
//! never goes stale after an edit, undo or reload.

use march_edit::DeclPath;
use march_studio_inspector::model::source::{Doc, Schemas, SourceError};
use march_studio_inspector::model::text::unquote;
use march_studio_inspector::model::values::list_items;
use std::collections::BTreeMap;

/// One role (`countryLeader { … }`) of the character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleModel {
    /// Construct keyword (`advisor`).
    pub keyword: String,
    /// Its path (`advisor` segment `""`, a second one `#2`).
    pub path: DeclPath,
    /// Fields as written (canonical text).
    pub fields: BTreeMap<String, String>,
    /// Clauses as written (`available`: `stability > 30%`).
    pub clauses: BTreeMap<String, String>,
}

impl RoleModel {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    /// The items of list field `name` (`traits = [a, b]`); empty when not
    /// written or not a plain list.
    pub fn list(&self, name: &str) -> Vec<String> {
        self.field(name).and_then(list_items).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterModel {
    pub path: DeclPath,
    pub keyword: String,
    /// The declaration's name (`LeopoldIII`).
    pub id: String,
    /// `for` target as written (`BEL`), if any.
    pub for_target: Option<String>,
    /// Fields as written (canonical text: strings quoted).
    pub fields: BTreeMap<String, String>,
    pub roles: Vec<RoleModel>,
}

impl CharacterModel {
    /// The character at `path` in `text`. `Err(Broken)` when the file has
    /// syntax errors (edits are refused then), `Err(NotFound)` when there is
    /// no such declaration.
    pub fn read(
        text: &str,
        path: &DeclPath,
        schemas: &Schemas,
    ) -> Result<CharacterModel, SourceError> {
        let doc = Doc::parse_with(text, schemas)?;
        let view = doc.view(path, schemas)?;
        let mut roles = Vec::new();
        for child in &view.children {
            let mut p = path.clone();
            p.segments
                .push((child.keyword.clone(), child.segment.clone()));
            let Ok(rv) = doc.view(&p, schemas) else {
                continue;
            };
            roles.push(RoleModel {
                keyword: child.keyword.clone(),
                path: p,
                fields: rv.fields.into_iter().collect(),
                clauses: rv.clauses.into_iter().collect(),
            });
        }
        Ok(CharacterModel {
            path: path.clone(),
            keyword: view.keyword,
            id: view.name,
            for_target: view.for_target.or_else(|| {
                // `for BEL`: the single path is the target.
                (view.for_path.len() == 1).then(|| view.for_path[0].clone())
            }),
            fields: view.fields.into_iter().collect(),
            roles,
        })
    }

    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    /// A string field's text (`"Leopold III"` → `Leopold III`); `None` when
    /// not written or not a plain string literal.
    pub fn text(&self, name: &str) -> Option<String> {
        self.field(name).and_then(unquote)
    }

    /// A bool field (`None`: not written).
    pub fn flag(&self, name: &str) -> Option<bool> {
        match self.field(name)?.trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    /// The roles with construct `keyword`.
    pub fn roles_of<'a>(&'a self, keyword: &'a str) -> impl Iterator<Item = &'a RoleModel> {
        self.roles.iter().filter(move |r| r.keyword == keyword)
    }

    pub fn has_role(&self, keyword: &str) -> bool {
        self.roles_of(keyword).next().is_some()
    }
}
