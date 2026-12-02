//! How a modifier reads in the game's tooltip: its label, its value as the
//! game prints it, and whether the game colours it good, bad or neutral
//! (the pack's `[[modifier]] good_when`, contract 2 §4.8).

use march_gamepack::data::{GoodWhen, ModifierDef, PackData, ParamType};
use march_studio_inspector::model::lexicon::humanize;
use march_studio_inspector::model::values::number_of;

/// The colour class of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Bad,
    Neutral,
}

/// The tone of `value` (in the unit shown, sign is what matters) for a
/// modifier; unknown modifiers follow the usual convention (higher is good).
pub fn tone(def: Option<&ModifierDef>, value: f64) -> Tone {
    let good_when = def.map_or(GoodWhen::Higher, ModifierDef::good_when);
    if value == 0.0 || value.is_nan() {
        return Tone::Neutral;
    }
    match (good_when, value > 0.0) {
        (GoodWhen::Neutral, _) => Tone::Neutral,
        (GoodWhen::Higher, true) | (GoodWhen::Lower, false) => Tone::Good,
        _ => Tone::Bad,
    }
}

/// One modifier as the tooltip shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ModifierLine {
    /// `Stability`, or the MARCH name humanized.
    pub label: String,
    /// `+10%`, `-0.5`, `Yes`; code as written.
    pub value: String,
    pub tone: Tone,
}

fn trim(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The modifier `name` (MARCH name) with value source `value`.
pub fn modifier_line(data: &PackData, name: &str, value: &str) -> ModifierLine {
    let def = data.modifiers.iter().find(|m| m.march_name == name);
    let label = def
        .map(|d| d.label.clone())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| humanize(name));
    let value = value.trim();
    let is_bool = def.is_some_and(|d| d.ty == Some(ParamType::Bool));
    let number = match value {
        "true" | "yes" if is_bool => Some(1.0),
        "false" | "no" if is_bool => Some(0.0),
        v => number_of(v),
    };
    let Some(n) = number else {
        return ModifierLine {
            label,
            value: value.to_owned(),
            tone: Tone::Neutral,
        };
    };
    let shown = if is_bool {
        if n != 0.0 { "Yes" } else { "No" }.to_owned()
    } else {
        let percent = value.ends_with('%');
        let sign = if n > 0.0 { "+" } else { "" };
        format!("{sign}{}{}", trim(n), if percent { "%" } else { "" })
    };
    ModifierLine {
        label,
        value: shown,
        tone: tone(def, n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(good_when: Option<GoodWhen>) -> ModifierDef {
        ModifierDef {
            game_name: "x".into(),
            march_name: "x".into(),
            ty: None,
            unit: None,
            categories: Vec::new(),
            label: String::new(),
            group: String::new(),
            description: String::new(),
            good_when,
        }
    }

    #[test]
    fn sign_and_good_when_decide_the_tone() {
        let higher = def(None);
        let lower = def(Some(GoodWhen::Lower));
        let neutral = def(Some(GoodWhen::Neutral));
        assert_eq!(tone(Some(&higher), 1.0), Tone::Good);
        assert_eq!(tone(Some(&higher), -1.0), Tone::Bad);
        assert_eq!(tone(Some(&lower), 1.0), Tone::Bad);
        assert_eq!(tone(Some(&lower), -1.0), Tone::Good);
        assert_eq!(tone(Some(&neutral), 5.0), Tone::Neutral);
        assert_eq!(tone(Some(&higher), 0.0), Tone::Neutral);
        assert_eq!(tone(None, 2.0), Tone::Good);
    }
}
