//! Editing `refs` clauses (`requires (A && (B || C))`) as expression trees,
//! keeping the user's structure where possible.

use march_ir::ir::RefExpr;

/// MARCH source of `e` (without the clause's outer parentheses); `name`
/// turns a generated ID into the name to write.
pub fn to_source(e: &RefExpr, name: &dyn Fn(&str) -> String) -> String {
    match e {
        RefExpr::Id(id) => name(id),
        RefExpr::And(parts) => join(parts, " && ", name, |p| matches!(p, RefExpr::Or(_))),
        RefExpr::Or(parts) => join(parts, " || ", name, |p| matches!(p, RefExpr::And(_))),
    }
}

fn join(
    parts: &[RefExpr],
    sep: &str,
    name: &dyn Fn(&str) -> String,
    needs_parens: fn(&RefExpr) -> bool,
) -> String {
    parts
        .iter()
        .map(|p| {
            let s = to_source(p, name);
            if needs_parens(p) { format!("({s})") } else { s }
        })
        .collect::<Vec<_>>()
        .join(sep)
}

/// Whether `id` appears anywhere in `e`.
pub fn contains(e: &RefExpr, id: &str) -> bool {
    match e {
        RefExpr::Id(x) => x == id,
        RefExpr::And(parts) | RefExpr::Or(parts) => parts.iter().any(|p| contains(p, id)),
    }
}

/// Every ID in `e`, in order.
pub fn ids(e: &RefExpr) -> Vec<&str> {
    match e {
        RefExpr::Id(x) => vec![x.as_str()],
        RefExpr::And(parts) | RefExpr::Or(parts) => parts.iter().flat_map(ids).collect(),
    }
}

/// `e` with `id` added: required as well (`&&`), or (`or`) as an
/// alternative in the last OR group (the last requirement when there is no
/// group yet).
pub fn add(e: Option<&RefExpr>, id: &str, or: bool) -> RefExpr {
    let new = RefExpr::Id(id.to_owned());
    let Some(e) = e else { return new };
    match (e.clone(), or) {
        (RefExpr::And(mut parts), false) => {
            parts.push(new);
            RefExpr::And(parts)
        }
        (other, false) => RefExpr::And(vec![other, new]),
        (RefExpr::Or(mut parts), true) => {
            parts.push(new);
            RefExpr::Or(parts)
        }
        (RefExpr::And(mut parts), true) => {
            let at = parts
                .iter()
                .rposition(|p| matches!(p, RefExpr::Or(_)))
                .unwrap_or(parts.len() - 1);
            parts[at] = add(Some(&parts[at]), id, true);
            RefExpr::And(parts)
        }
        (id_expr @ RefExpr::Id(_), true) => RefExpr::Or(vec![id_expr, new]),
    }
}

/// `e` without `id`; `None` when nothing is left. Single-member groups
/// collapse.
pub fn remove(e: &RefExpr, id: &str) -> Option<RefExpr> {
    match e {
        RefExpr::Id(x) if x == id => None,
        RefExpr::Id(_) => Some(e.clone()),
        RefExpr::And(parts) | RefExpr::Or(parts) => {
            let mut kept: Vec<RefExpr> = parts.iter().filter_map(|p| remove(p, id)).collect();
            match kept.len() {
                0 => None,
                1 => kept.pop(),
                _ if matches!(e, RefExpr::And(_)) => Some(RefExpr::And(kept)),
                _ => Some(RefExpr::Or(kept)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> RefExpr {
        RefExpr::Id(s.into())
    }
    fn src(e: &RefExpr) -> String {
        to_source(e, &|s| s.to_uppercase())
    }

    #[test]
    fn prints_with_needed_parens() {
        let e = RefExpr::And(vec![id("a"), RefExpr::Or(vec![id("b"), id("c")])]);
        assert_eq!(src(&e), "A && (B || C)");
        let e = RefExpr::Or(vec![id("a"), RefExpr::And(vec![id("b"), id("c")])]);
        assert_eq!(src(&e), "A || (B && C)");
    }

    #[test]
    fn add_and_or() {
        assert_eq!(src(&add(None, "a", true)), "A");
        let e = add(Some(&id("a")), "b", false);
        assert_eq!(src(&e), "A && B");
        assert_eq!(src(&add(Some(&e), "c", false)), "A && B && C");
        assert_eq!(src(&add(Some(&e), "c", true)), "A && (B || C)");
        let e = RefExpr::And(vec![RefExpr::Or(vec![id("a"), id("b")]), id("c")]);
        assert_eq!(src(&add(Some(&e), "d", true)), "(A || B || D) && C");
        assert_eq!(src(&add(Some(&id("a")), "b", true)), "A || B");
    }

    #[test]
    fn remove_collapses() {
        let e = RefExpr::And(vec![id("a"), RefExpr::Or(vec![id("b"), id("c")])]);
        assert_eq!(src(&remove(&e, "b").unwrap()), "A && C");
        assert_eq!(src(&remove(&e, "a").unwrap()), "B || C");
        assert_eq!(remove(&id("a"), "a"), None);
        assert!(contains(&e, "c") && !contains(&e, "d"));
        assert_eq!(ids(&e), ["a", "b", "c"]);
    }
}
