//! A field's restriction on what may be picked (`owner == BEL`): a small
//! condition language over the candidate's map data. Conditions it cannot
//! read are shown to the user but not enforced (the checker still reports
//! them); a fuller evaluator (the checker's comptime machinery) plugs in
//! through [`ConstraintEval`].
//!
//! Grammar: `a || b`, `a && b` (also `or`, `and`), `!a` / `not a`,
//! parentheses, `field op value` with `==`, `!=`, `<`, `<=`, `>`, `>=`, a
//! bare boolean field (`coastal`), and `has_core(TAG)`. Fields may be
//! written on a receiver (`s.owner`). Fields: `owner`, `controller`, `id`,
//! `tag`, `state`, `category`, `manpower`, `coastal`, `terrain`,
//! `continent`, `name`.

use march_map::{Layered, Map};
use march_studio_ui::PickedItem;

/// An evaluator from elsewhere (e.g. the checker's): `Some(ok)` when it can
/// decide, `None` to fall back to the built-in one.
pub type ConstraintEval = Box<dyn Fn(&Map, &PickedItem) -> Option<bool>>;

#[derive(Debug, Clone, PartialEq)]
pub enum Constraint {
    Or(Box<Constraint>, Box<Constraint>),
    And(Box<Constraint>, Box<Constraint>),
    Not(Box<Constraint>),
    Cmp(String, Op, String),
    Flag(String),
    HasCore(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

const FIELDS: &[&str] = &[
    "owner",
    "controller",
    "id",
    "tag",
    "state",
    "category",
    "manpower",
    "coastal",
    "terrain",
    "continent",
    "name",
];

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Str(String),
    Sym(&'static str),
}

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let two = src.get(i..i + 2).unwrap_or("");
        let sym2 = ["==", "!=", "<=", ">=", "&&", "||"]
            .into_iter()
            .find(|s| *s == two);
        if let Some(s) = sym2 {
            out.push(Tok::Sym(s));
            i += 2;
            continue;
        }
        if let Some(s) = ["(", ")", "!", "<", ">", ","]
            .into_iter()
            .find(|s| s.as_bytes()[0] == b[i])
        {
            out.push(Tok::Sym(s));
            i += 1;
            continue;
        }
        if c == '"' {
            let end = src[i + 1..].find('"').ok_or("unterminated string")?;
            out.push(Tok::Str(src[i + 1..i + 1 + end].to_owned()));
            i += end + 2;
            continue;
        }
        if c.is_alphanumeric() || c == '_' || c == '.' || c == '-' {
            let start = i;
            while i < b.len() && ((b[i] as char).is_alphanumeric() || b"_.-".contains(&b[i])) {
                i += 1;
            }
            out.push(Tok::Word(src[start..i].to_owned()));
            continue;
        }
        return Err(format!("unexpected `{c}`"));
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).cloned();
        self.at += 1;
        t
    }
    fn eat(&mut self, sym: &str) -> bool {
        let hit = match self.peek() {
            Some(Tok::Sym(s)) => *s == sym,
            Some(Tok::Word(w)) => w == sym,
            _ => false,
        };
        if hit {
            self.at += 1;
        }
        hit
    }
    fn or(&mut self) -> Result<Constraint, String> {
        let mut l = self.and()?;
        while self.eat("||") || self.eat("or") {
            l = Constraint::Or(Box::new(l), Box::new(self.and()?));
        }
        Ok(l)
    }
    fn and(&mut self) -> Result<Constraint, String> {
        let mut l = self.unary()?;
        while self.eat("&&") || self.eat("and") {
            l = Constraint::And(Box::new(l), Box::new(self.unary()?));
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Constraint, String> {
        if self.eat("!") || self.eat("not") {
            return Ok(Constraint::Not(Box::new(self.unary()?)));
        }
        if self.eat("(") {
            let e = self.or()?;
            if !self.eat(")") {
                return Err("missing `)`".into());
            }
            return Ok(e);
        }
        self.atom()
    }
    fn value(&mut self) -> Result<String, String> {
        match self.next() {
            Some(Tok::Word(w)) => {
                // `State(6)` → `6`.
                if (w == "State" || w == "Province") && self.eat("(") {
                    let v = self.value()?;
                    if !self.eat(")") {
                        return Err("missing `)`".into());
                    }
                    return Ok(v);
                }
                Ok(w)
            }
            Some(Tok::Str(s)) => Ok(s),
            _ => Err("expected a value".into()),
        }
    }
    fn atom(&mut self) -> Result<Constraint, String> {
        let Some(Tok::Word(w)) = self.next() else {
            return Err("expected a condition".into());
        };
        let field = w.rsplit('.').next().unwrap_or(&w).to_owned();
        if field == "has_core" || field == "is_core_of" {
            if !self.eat("(") {
                return Err("expected `(`".into());
            }
            let v = self.value()?;
            if !self.eat(")") {
                return Err("missing `)`".into());
            }
            return Ok(Constraint::HasCore(v));
        }
        if !FIELDS.contains(&field.as_str()) {
            return Err(format!("`{w}` is not something the picker knows"));
        }
        let op = match self.peek() {
            Some(Tok::Sym("==")) => Op::Eq,
            Some(Tok::Sym("!=")) => Op::Ne,
            Some(Tok::Sym("<")) => Op::Lt,
            Some(Tok::Sym("<=")) => Op::Le,
            Some(Tok::Sym(">")) => Op::Gt,
            Some(Tok::Sym(">=")) => Op::Ge,
            _ => return Ok(Constraint::Flag(field)),
        };
        self.at += 1;
        Ok(Constraint::Cmp(field, op, self.value()?))
    }
}

impl Constraint {
    pub fn parse(src: &str) -> Result<Constraint, String> {
        let mut p = Parser {
            toks: lex(src)?,
            at: 0,
        };
        let c = p.or()?;
        if p.at != p.toks.len() {
            return Err("unexpected text after the condition".into());
        }
        Ok(c)
    }

    /// The tag a plain `owner == TAG` (possibly inside `&&`) pins: the
    /// picker opens filtered to it.
    pub fn owner_tag(&self) -> Option<&str> {
        match self {
            Constraint::Cmp(f, Op::Eq, v) if f == "owner" || f == "tag" => Some(v),
            Constraint::And(a, b) => a.owner_tag().or_else(|| b.owner_tag()),
            _ => None,
        }
    }

    /// Whether `item` meets the constraint on `map` as the mod starts it
    /// (its setups' owners, controllers and cores over the game's).
    pub fn eval(&self, map: Layered<'_>, item: &PickedItem) -> bool {
        match self {
            Constraint::Or(a, b) => a.eval(map, item) || b.eval(map, item),
            Constraint::And(a, b) => a.eval(map, item) && b.eval(map, item),
            Constraint::Not(a) => !a.eval(map, item),
            Constraint::Flag(f) => field(map, item, f).is_some_and(|v| truthy(&v)),
            Constraint::HasCore(tag) => cores(map, item).iter().any(|c| c == tag),
            Constraint::Cmp(f, op, want) => {
                let Some(have) = field(map, item, f) else {
                    return *op == Op::Ne;
                };
                let ord = match (have.parse::<f64>(), want.parse::<f64>()) {
                    (Ok(a), Ok(b)) => a.partial_cmp(&b),
                    _ if matches!(want.as_str(), "yes" | "no" | "true" | "false") => {
                        Some(truthy(&have).cmp(&truthy(want)))
                    }
                    _ => Some(have.to_lowercase().cmp(&want.to_lowercase())),
                };
                let Some(ord) = ord else {
                    return false;
                };
                use std::cmp::Ordering::*;
                match op {
                    Op::Eq => ord == Equal,
                    Op::Ne => ord != Equal,
                    Op::Lt => ord == Less,
                    Op::Le => ord != Greater,
                    Op::Gt => ord == Greater,
                    Op::Ge => ord != Less,
                }
            }
        }
    }
}

fn truthy(v: &str) -> bool {
    matches!(v, "yes" | "true" | "1")
}

fn cores(map: Layered<'_>, item: &PickedItem) -> Vec<String> {
    let state = match item {
        PickedItem::State(s) => map.state(*s),
        PickedItem::Province(p) => map.state_of(*p).and_then(|s| map.state(s)),
        PickedItem::Country(_) => None,
    };
    state.map(|s| s.cores.clone()).unwrap_or_default()
}

/// A candidate's field as text (numbers and `yes`/`no` included).
fn field(map: Layered<'_>, item: &PickedItem, name: &str) -> Option<String> {
    let yes_no = |b: bool| if b { "yes" } else { "no" }.to_owned();
    let continent = |p: u32| {
        let c = map.map.province(p)?.def.continent as usize;
        map.map.continents().get(c.checked_sub(1)?).cloned()
    };
    match item {
        PickedItem::Country(tag) => match name {
            "tag" | "id" | "owner" | "controller" => Some(tag.clone()),
            "name" => map.map.country(tag).map(|c| c.name.clone()),
            _ => None,
        },
        PickedItem::State(id) => {
            let s = map.state(*id)?;
            match name {
                "id" | "state" => Some(id.to_string()),
                "owner" | "tag" => s.owner.clone(),
                "controller" => s.controller.clone().or_else(|| s.owner.clone()),
                "category" => s.category.clone(),
                "manpower" => Some(s.manpower.to_string()),
                "name" => Some(s.name.clone()),
                "coastal" => Some(yes_no(
                    s.provinces
                        .iter()
                        .any(|&p| map.map.province(p).is_some_and(|p| p.coastal)),
                )),
                "continent" => s.provinces.first().and_then(|&p| continent(p)),
                _ => None,
            }
        }
        PickedItem::Province(id) => {
            let p = map.map.province(*id)?;
            match name {
                "id" => Some(id.to_string()),
                "state" => map.state_of(*id).map(|s| s.to_string()),
                "owner" | "tag" => map.owner_of(*id).map(str::to_owned),
                "controller" => map.controller_of(*id).map(str::to_owned),
                "coastal" => Some(yes_no(p.coastal)),
                "terrain" => Some(p.def.terrain.clone()),
                "continent" => continent(*id),
                "category" | "manpower" | "name" => {
                    let s = map.state(map.state_of(*id)?)?;
                    field(map, &PickedItem::State(s.id), name)
                }
                _ => None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_forms() {
        assert_eq!(
            Constraint::parse("owner == BEL").unwrap(),
            Constraint::Cmp("owner".into(), Op::Eq, "BEL".into())
        );
        assert!(Constraint::parse("s.owner == BEL && !(coastal) || has_core(HOL)").is_ok());
        assert!(Constraint::parse("manpower >= 10000 and state != State(6)").is_ok());
        assert_eq!(
            Constraint::parse("owner == BEL && manpower > 3")
                .unwrap()
                .owner_tag(),
            Some("BEL")
        );
    }

    #[test]
    fn unknown_forms_are_errors() {
        assert!(Constraint::parse("isFriendOf(BEL)").is_err());
        assert!(Constraint::parse("owner ==").is_err());
        assert!(Constraint::parse("(owner == BEL").is_err());
        assert!(Constraint::parse("owner == BEL extra").is_err());
    }
}
