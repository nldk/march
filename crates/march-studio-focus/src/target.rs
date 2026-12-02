//! The country a focus tree is for (`focusTree Belgium for BEL`), shown
//! under the tree's title with a map button (Studio part 2): picking a
//! country on the map rewrites the tag with its name comment.

use march_edit::{DeclPath, EditOp};
use march_studio_ui::maplit::{
    MapLitKind, MapLiteral, Names, ends_line, parse_value, replace_value,
};
use march_studio_ui::{PickKind, PickRequest};
use march_syntax::ast::{DeclName, GenericDecl};
use std::path::{Path, PathBuf};

/// Where the tree's country is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeTarget {
    pub file: PathBuf,
    /// The document text the spans are from.
    pub text: String,
    /// The tag's byte range (`BEL` of `for BEL`), when written.
    pub range: Option<(u32, u32)>,
    /// Where `for <tag>` goes when there is no `for` clause.
    pub insert_at: u32,
}

impl TreeTarget {
    /// Reads the target of `decl` (a declaration of `text`, the document
    /// at `file`). A one-word `for X` is a tag unless it is a scope type
    /// (`for Country`); `for Country BEL` has the tag as its target.
    pub fn read(file: &Path, text: &str, decl: &GenericDecl) -> TreeTarget {
        let name_end = match &decl.name {
            Some(DeclName::Ident(i)) => i.span.end,
            Some(DeclName::Str(s)) => s.span.end,
            None => decl.keyword.span.end,
        };
        let (range, insert_at) = match &decl.for_clause {
            Some(f) => {
                let range = match (&f.target, f.path.as_slice()) {
                    (Some(t), _) => Some((t.span.start, t.span.end)),
                    (None, [one]) if one.text != "Country" => Some((one.span.start, one.span.end)),
                    _ => None,
                };
                (range, f.span.end)
            }
            None => (None, name_end),
        };
        TreeTarget {
            file: file.to_owned(),
            text: text.to_owned(),
            range,
            insert_at,
        }
    }

    /// The tag as written (`BEL`), if any.
    pub fn tag(&self) -> Option<&str> {
        let (s, e) = self.range?;
        self.text.get(s as usize..e as usize)
    }

    /// The chip text: `BEL · Belgium`, or a hint without a tag.
    pub fn label(&self, names: &Names) -> String {
        match self.tag() {
            Some(tag) => names.hover_text(&MapLiteral {
                kind: MapLitKind::Country,
                id: tag.to_owned(),
                range: 0..tag.len(),
            }),
            None => "no country (pick one)".to_owned(),
        }
    }

    /// The picker request: preselects the tag, writes the pick.
    pub fn request(&self) -> PickRequest {
        let kind = PickKind::Country;
        let (file, text, range, at) = (
            self.file.clone(),
            self.text.clone(),
            self.range,
            self.insert_at,
        );
        PickRequest {
            kind,
            current: self.tag().and_then(|t| parse_value(t, kind)),
            constraint: None,
            on_pick: Box::new(move |p| match range {
                Some((s, e)) => vec![replace_value(&file, &text, s as usize..e as usize, p)],
                None => vec![EditOp::ReplaceText {
                    file,
                    start: at,
                    end: at,
                    text: format!(" for {}", p.to_march(ends_line(&text, at as usize))),
                }],
            }),
        }
    }
}

/// The target of `tree` in the workspace, with its chip text.
pub fn of_workspace(ws: &march_edit::Workspace, tree: &DeclPath) -> Option<(String, TreeTarget)> {
    let doc = ws.document(&tree.file)?;
    let decl = ws.decl(tree)?;
    let target = TreeTarget::read(&tree.file, &doc.text, decl);
    let game = ws.latest_check().and_then(|s| s.game.clone());
    let label = target.label(&Names::cached(game.as_ref()));
    Some((label, target))
}

#[cfg(test)]
mod tests {
    use super::*;
    use march_diagnostics::FileId;
    use march_studio_ui::{PickNames, Picked, pick};
    use march_syntax::ast::ItemKind;

    fn target(text: &str) -> TreeTarget {
        let (ast, _) = march_syntax::parse(FileId(0), text);
        let decl = ast
            .items
            .iter()
            .find_map(|i| match &i.kind {
                ItemKind::Declaration(d) => Some(d.clone()),
                _ => None,
            })
            .expect("a declaration");
        TreeTarget::read(Path::new("src/tree.march"), text, &decl)
    }

    fn pick_with_names(t: &TreeTarget, p: Picked) -> String {
        let mut names = PickNames::default();
        names.countries.insert("HOL".into(), "Netherlands".into());
        let ops = pick::with_names(&names, || (t.request().on_pick)(&p));
        let EditOp::ReplaceText {
            start, end, text, ..
        } = &ops[0]
        else {
            panic!("{ops:?}")
        };
        format!(
            "{}{text}{}",
            &t.text[..*start as usize],
            &t.text[*end as usize..]
        )
    }

    #[test]
    fn tree_target_is_preselected_and_replaced() {
        let t = target("focusTree Belgium for BEL {\n}\n");
        assert_eq!(t.tag(), Some("BEL"));
        let req = t.request();
        assert_eq!(req.kind, PickKind::Country);
        assert_eq!(req.current, Some(Picked::Country("BEL".into())));
        assert_eq!(
            pick_with_names(&t, Picked::Country("HOL".into())),
            "focusTree Belgium for HOL /* Netherlands */ {\n}\n"
        );
    }

    #[test]
    fn tree_without_tag_gets_one() {
        let t = target("focusTree Generic {\n}\n");
        assert_eq!(t.tag(), None);
        assert_eq!(t.request().current, None);
        assert_eq!(
            pick_with_names(&t, Picked::Country("HOL".into())),
            "focusTree Generic for HOL /* Netherlands */ {\n}\n"
        );
        assert_eq!(t.label(&Names::default()), "no country (pick one)");
        // `for Country` names the type, not a tag.
        assert_eq!(target("focusTree G for Country {\n}\n").tag(), None);
    }
}
