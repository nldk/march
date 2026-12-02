//! Modifier colours follow the game's convention, from the HOI4 pack's
//! data (the same data the build uses).

use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use march_studio_spirit::tone::{Tone, modifier_line};

/// Review focus 1: a modifier the game shows inverted (consumer goods:
/// higher is worse) is red for positive values, green for negative ones,
/// like the game's tooltips; ordinary ones the other way round.
#[test]
fn modifier_sign_follows_game_convention() {
    let pack = Hoi4Pack::bundled().unwrap();
    let data = pack.data();
    let tone = |name: &str, value: &str| modifier_line(data, name, value).tone;
    // Higher is better.
    assert_eq!(tone("stability", "5%"), Tone::Good);
    assert_eq!(tone("stability", "-5%"), Tone::Bad);
    assert_eq!(tone("politicalPowerGain", "0.1"), Tone::Good);
    assert_eq!(tone("researchSpeed", "-10%"), Tone::Bad);
    // Higher is worse.
    assert_eq!(tone("consumerGoods", "5%"), Tone::Bad);
    assert_eq!(tone("consumerGoods", "-5%"), Tone::Good);
    assert_eq!(tone("trainingTime", "10%"), Tone::Bad);
    assert_eq!(tone("politicalPowerCost", "0.5"), Tone::Bad);
    assert_eq!(tone("justifyWarGoalTime", "-20%"), Tone::Good);
    assert_eq!(tone("supplyConsumption", "-10%"), Tone::Good);
    assert_eq!(tone("disableStrategicRedeployment", "true"), Tone::Bad);
    // Zero, and values that are not numbers, are neutral.
    assert_eq!(tone("stability", "0%"), Tone::Neutral);
    assert_eq!(tone("stability", "someConstant"), Tone::Neutral);
    // Unknown modifiers: the game's usual convention.
    assert_eq!(tone("notAModifier", "1"), Tone::Good);
}

#[test]
fn modifier_lines_read_like_the_game() {
    let pack = Hoi4Pack::bundled().unwrap();
    let data = pack.data();
    let line = |name: &str, value: &str| {
        let l = modifier_line(data, name, value);
        (l.label, l.value)
    };
    assert_eq!(line("stability", "-5%"), ("Stability".into(), "-5%".into()));
    assert_eq!(
        line("productionSpeedIndustrialComplex", "10%"),
        ("Civilian factory construction speed".into(), "+10%".into())
    );
    assert_eq!(
        line("politicalPowerGain", "0.1"),
        ("Daily political power".into(), "+0.1".into())
    );
    assert_eq!(
        line("disableStrategicRedeployment", "true"),
        ("Strategic redeployment disabled".into(), "Yes".into())
    );
    // Unlabelled: the name, humanized; code values as written.
    assert_eq!(
        line("someNewModifier", "X * 2"),
        ("Some new modifier".into(), "X * 2".into())
    );
}
