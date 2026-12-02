//! Map picker requests of the event editor (Studio part 2): the "Fires
//! for" target (`for Country BEL`, `for State State(977)`) and fields typed
//! as states, provinces or countries. Each request preselects the current
//! value and writes the pick with its name comment
//! (`march_studio_ui::Picked::to_march`), replacing an old one.

use crate::model::EventModel;
use march_edit::EditOp;
use march_ir::types::Type;
use march_studio_ui::maplit::{ends_line, parse_value, replace_value};
use march_studio_ui::{PickKind, PickRequest};

/// The picker kind for a scope type name (`State`, `Province`, `Country`).
pub fn kind_for_scope(scope: &str) -> Option<PickKind> {
    match scope {
        "State" => Some(PickKind::State),
        "Province" => Some(PickKind::Province),
        "Country" => Some(PickKind::Country),
        _ => None,
    }
}

/// The picker kind for a field type (`State`, `List<Country>`…).
pub fn kind_for_type(ty: &Type) -> Option<PickKind> {
    match ty {
        Type::Scope(s) => kind_for_scope(s),
        Type::List(inner) => match kind_for_type(inner)? {
            PickKind::State => Some(PickKind::States),
            PickKind::Province => Some(PickKind::Provinces),
            PickKind::Country => Some(PickKind::Countries),
            _ => None,
        },
        _ => None,
    }
}

/// `for Country BEL` → (`Country`, the target's byte range, if written).
fn for_parts(m: &EventModel) -> Option<(String, Option<(u32, u32)>)> {
    let (text, _, end) = m.for_clause.as_ref()?;
    let rest = text.trim().strip_prefix("for")?.trim_start();
    Some(match rest.split_once(char::is_whitespace) {
        Some((scope, target)) => {
            let target = target.trim();
            (scope.to_owned(), Some((end - target.len() as u32, *end)))
        }
        None => (rest.to_owned(), None),
    })
}

/// The request picking the event's `for` target; `None` when the event is
/// not for a state, province or country. `text`: the document `m` was read
/// from.
pub fn fires_for_request(m: &EventModel, text: &str) -> Option<PickRequest> {
    let (scope, target) = for_parts(m)?;
    let kind = kind_for_scope(&scope)?;
    let file = m.path.file.clone();
    let doc = text.to_owned();
    Some(match target {
        Some((s, e)) => PickRequest {
            kind,
            current: parse_value(&text[s as usize..e as usize], kind),
            constraint: None,
            on_pick: Box::new(move |p| vec![replace_value(&file, &doc, s as usize..e as usize, p)]),
        },
        None => {
            let at = m.for_clause.as_ref().map_or(m.name_end, |c| c.2);
            PickRequest {
                kind,
                current: None,
                constraint: None,
                on_pick: Box::new(move |p| {
                    vec![EditOp::ReplaceText {
                        file,
                        start: at,
                        end: at,
                        text: format!(" {}", p.to_march(ends_line(&doc, at as usize))),
                    }]
                }),
            }
        }
    })
}

/// The request picking the value of field `field` of `m` (the event or an
/// option, read from `text`); `kind` from the field's type.
pub fn field_request(m: &EventModel, text: &str, field: &str, kind: PickKind) -> PickRequest {
    let span = m.field_spans.get(field).copied();
    let current = span.and_then(|(s, e)| parse_value(&text[s as usize..e as usize], kind));
    let (file, decl, field, doc) = (
        m.path.file.clone(),
        m.path.clone(),
        field.to_owned(),
        text.to_owned(),
    );
    PickRequest {
        kind,
        current,
        constraint: None,
        on_pick: Box::new(move |p| match span {
            Some((s, e)) => vec![replace_value(&file, &doc, s as usize..e as usize, p)],
            // A new field: the comment stays inside the value's line.
            None => vec![EditOp::SetField {
                decl,
                field,
                value: Some(p.to_march(false)),
            }],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use march_edit::DeclPath;
    use march_studio_ui::{PickNames, Picked, pick};
    use std::path::PathBuf;

    fn path(name: &str) -> DeclPath {
        DeclPath {
            file: PathBuf::from("src/events.march"),
            segments: vec![("event".into(), name.into())],
        }
    }

    fn names() -> PickNames {
        let mut n = PickNames::default();
        n.states.insert(6, "Flanders".into());
        n.states.insert(977, "Antwerp".into());
        n.countries.insert("FRA".into(), "France".into());
        n
    }

    fn apply(text: &str, op: &EditOp) -> String {
        let EditOp::ReplaceText {
            start,
            end,
            text: t,
            ..
        } = op
        else {
            panic!("{op:?}")
        };
        format!("{}{t}{}", &text[..*start as usize], &text[*end as usize..])
    }

    fn run(req: PickRequest, p: Picked) -> Vec<EditOp> {
        pick::with_names(&names(), || (req.on_pick)(&p))
    }

    #[test]
    fn fires_for_requests() {
        // Country target: preselected, replaced with its name.
        let text = "event Floods for Country BEL {\n    title = \"F\"\n}\n";
        let m = EventModel::read(text, &path("Floods"), "option").unwrap();
        let req = fires_for_request(&m, text).unwrap();
        assert_eq!(req.kind, PickKind::Country);
        assert_eq!(req.current, Some(Picked::Country("BEL".into())));
        let ops = run(req, Picked::Country("FRA".into()));
        assert_eq!(
            apply(text, &ops[0]),
            "event Floods for Country FRA /* France */ {\n    title = \"F\"\n}\n"
        );

        // State event: `State(977)` is the target.
        let text = "event Boom for State State(977) /* Antwerp */ {\n}\n";
        let m = EventModel::read(text, &path("Boom"), "option").unwrap();
        let req = fires_for_request(&m, text).unwrap();
        assert_eq!(req.kind, PickKind::State);
        assert_eq!(req.current, Some(Picked::State(977)));
        let ops = run(req, Picked::State(6));
        assert_eq!(
            apply(text, &ops[0]),
            "event Boom for State State(6) /* Flanders */ {\n}\n"
        );

        // No target yet: inserted after the scope.
        let text = "event Any for State {\n}\n";
        let m = EventModel::read(text, &path("Any"), "option").unwrap();
        let req = fires_for_request(&m, text).unwrap();
        assert_eq!((req.kind, req.current.clone()), (PickKind::State, None));
        let ops = run(req, Picked::State(6));
        assert_eq!(
            apply(text, &ops[0]),
            "event Any for State State(6) /* Flanders */ {\n}\n"
        );

        // Not geographic, or no `for`: no button.
        for text in ["event A for Unit {\n}\n", "event A {\n}\n"] {
            let m = EventModel::read(text, &path("A"), "option").unwrap();
            assert!(fires_for_request(&m, text).is_none(), "{text}");
        }
    }

    #[test]
    fn field_requests() {
        let text = "event E for Country BEL {\n    region = State(6) // Flanders\n}\n";
        let m = EventModel::read(text, &path("E"), "option").unwrap();
        let req = field_request(&m, text, "region", PickKind::State);
        assert_eq!(req.current, Some(Picked::State(6)));
        let ops = run(req, Picked::State(977));
        assert_eq!(
            apply(text, &ops[0]),
            "event E for Country BEL {\n    region = State(977) // Antwerp\n}\n"
        );
        // Not written yet: a SetField with the name inside the line.
        let req = field_request(&m, text, "allies", PickKind::Countries);
        assert_eq!(req.current, None);
        let ops = run(req, Picked::Countries(vec!["FRA".into()]));
        assert_eq!(
            ops,
            vec![EditOp::SetField {
                decl: path("E"),
                field: "allies".into(),
                value: Some("[FRA /* France */]".into()),
            }]
        );
    }

    #[test]
    fn kinds_from_types() {
        assert_eq!(
            kind_for_type(&Type::Scope("State".into())),
            Some(PickKind::State)
        );
        assert_eq!(
            kind_for_type(&Type::List(Box::new(Type::Scope("Country".into())))),
            Some(PickKind::Countries)
        );
        assert_eq!(kind_for_type(&Type::Scope("Unit".into())), None);
        assert_eq!(kind_for_type(&Type::String), None);
    }
}
