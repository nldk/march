//! Condition source → a short English line for tooltips ("Stability below
//! 30% and not at war"), with the labels the Inspector uses (pack data).
//! Anything the condition rows cannot read is shown as written.

use march_gamepack::data::PackData;
use march_studio_inspector::model::conds::{Cond, Logic, parse_cond_list};
use march_studio_inspector::model::lexicon::{self, Lexicon};

/// `text` (a clause's condition) in words; empty for empty text.
pub fn summarize(text: &str, data: Option<&PackData>) -> String {
    let empty = PackData::default();
    let data = data.unwrap_or(&empty);
    let lex = Lexicon::new(data);
    let conds = parse_cond_list(text, &lex);
    let words: Vec<String> = conds.iter().map(|c| render(c, data, true)).collect();
    let mut out = words.join(" and ");
    if let Some(first) = out.get(..1) {
        out = first.to_uppercase() + &out[1..];
    }
    out
}

fn property_label(data: &PackData, name: &str) -> String {
    lexicon::property(data, None, name)
        .map(lexicon::property_label)
        .or_else(|| {
            let calls = lexicon::calls(&data.triggers, None, name);
            calls.first().map(|c| lexicon::call_label(c))
        })
        .unwrap_or_else(|| lexicon::humanize(name))
        .to_lowercase()
}

fn target(target: &[String]) -> String {
    target.iter().map(|t| format!("{t}: ")).collect()
}

fn render(c: &Cond, data: &PackData, top: bool) -> String {
    match c {
        Cond::Compare {
            target: t,
            name,
            op,
            value,
        } => format!(
            "{}{} {} {value}",
            target(t),
            property_label(data, name),
            op.words()
        ),
        Cond::Flag { target: t, name } => format!("{}{}", target(t), property_label(data, name)),
        Cond::Call {
            target: t,
            name,
            args,
        } => {
            let args: Vec<&str> = args.iter().map(|a| a.value.as_str()).collect();
            if args.is_empty() {
                format!("{}{}", target(t), property_label(data, name))
            } else {
                format!(
                    "{}{} {}",
                    target(t),
                    property_label(data, name),
                    args.join(", ")
                )
            }
        }
        Cond::SameScope { left, op, right } => {
            let side = |s: &str| {
                s.split('.')
                    .map(|p| p.trim().to_owned())
                    .collect::<Vec<_>>()
                    .join("'s ")
            };
            format!("{} {} {}", side(&left.join(".")), op.words(), side(right))
        }
        Cond::Not(inner) => format!("not {}", render(inner, data, false)),
        Cond::Group { op, items, .. } => {
            let sep = match op {
                Logic::And => " and ",
                Logic::Or => " or ",
            };
            let inner: Vec<String> = items.iter().map(|i| render(i, data, false)).collect();
            if top {
                inner.join(sep)
            } else {
                format!("({})", inner.join(sep))
            }
        }
        Cond::Code(code) => code.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_without_pack_data() {
        assert_eq!(summarize("", None), "");
        // Unknown names stay as written; the parts still read as a list.
        assert_eq!(
            summarize("stability < 30% && !atWar", None),
            "Stability < 30% and not atWar"
        );
    }
}
