//! A required additional cost with a part that is not mana (CR 601.2b, 601.2h,
//! 118.8): "As an additional cost to cast this spell, discard a card" and the
//! sacrifice form lower to `Casting::AdditionalCost`; a part the lowering does
//! not take keeps `shape:additional cost parts`.
//!
//! A choice, "sacrifice a creature or pay {3}{B}" (CR 118.8), lowers to one
//! `CostPart::OneOf` part (the M1P-13a lane), anywhere a cost is lowered.
//!
//! The samples are the release's own `AdditionalCost` bodies (Oracle ids
//! `1cb0610b`, `498c10c9`, `540693f3`, `d437ecc2`).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::casting;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::CostPart;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lowered(x: &str) -> Casting {
    match casting::ability(&json(x)) {
        Some(Ok(Ability::Casting(c))) => *c,
        other => panic!("not a casting ability: {other:?}"),
    }
}

fn refusal(x: &str) -> String {
    match casting::ability(&json(x)) {
        Some(Err(e)) => e,
        other => panic!("not refused: {other:?}"),
    }
}

/// `1cb0610b` and `498c10c9`: discard a card.
const DISCARD: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]},"optional":false,"repetition":"Once"}}"#;

/// `540693f3`: sacrifice a creature.
const SACRIFICE: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]},"optional":false,"repetition":"Once"}}"#;

const RANDOM: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":true}}]},"optional":false,"repetition":"Once"}}"#;

const LIFE: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Life":{"args":2,"kind":"Constant"}}]},"optional":false,"repetition":"Once"}}"#;

const MANA_ONLY: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Mana":[{"Generic":1}]}]},"optional":false,"repetition":"Once"}}"#;

const OPTIONAL: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]},"optional":true,"repetition":"Once"}}"#;

/// CR 601.2b: a required discard of one card is the cost's own part.
#[test]
fn a_discard_additional_cost_lowers() {
    let Casting::AdditionalCost(c) = lowered(DISCARD) else {
        panic!("not an additional cost");
    };
    assert!(matches!(
        c.parts.as_slice(),
        [CostPart::Discard {
            count: 1,
            random: false,
            ..
        }]
    ));
}

#[test]
fn a_sacrifice_additional_cost_lowers() {
    let Casting::AdditionalCost(c) = lowered(SACRIFICE) else {
        panic!("not an additional cost");
    };
    assert!(matches!(
        c.parts.as_slice(),
        [CostPart::Sacrifice { count: 1, .. }]
    ));
}

/// A part the engine cannot pay while casting, a random discard, an optional
/// cost and a repetition keep their refusal by name.
#[test]
fn other_shapes_keep_the_refusal() {
    for x in [RANDOM, LIFE, OPTIONAL] {
        assert_eq!(refusal(x), "shape:additional cost parts", "{x}");
    }
}

#[test]
fn a_mana_only_additional_cost_is_still_mana() {
    assert!(matches!(lowered(MANA_ONLY), Casting::AdditionalMana(_)));
}

/// `d437ecc2`: sacrifice a creature or pay {3}{B}.
const CHOICE: &str = r#"{"args":{"AdditionalCost":{"cost":{"parts":[{"Choice":[{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]},{"parts":[{"Mana":[{"Generic":3},{"Color":"Black"}]}]}]}]},"optional":false,"repetition":"Once"}},"kind":"Casting"}"#;

/// CR 601.2b, 118.8: a required cost paid one way of two is one `OneOf`
/// part whose options are a sacrifice and mana.
#[test]
fn a_choice_additional_cost_lowers_to_one_of() {
    let a = gx_front::lower::ability::ability(&json(CHOICE)).expect("lowers");
    let Ability::Casting(c) = a else {
        panic!("not a casting ability: {a:?}");
    };
    let Casting::AdditionalCost(c) = *c else {
        panic!("not an additional cost");
    };
    let [CostPart::OneOf(opts)] = c.parts.as_slice() else {
        panic!("not one choice: {:?}", c.parts);
    };
    assert!(matches!(
        (&opts[0].parts[..], &opts[1].parts[..]),
        ([CostPart::Sacrifice { count: 1, .. }], [CostPart::Mana(m)]) if m.generic == 3 && m.pips[2] == 1
    ));
}

/// A choice with fewer than two options keeps a refusal by name.
#[test]
fn a_one_option_choice_is_refused() {
    let one = r#"{"parts":[{"Choice":[{"parts":[{"Mana":[{"Generic":3}]}]}]}]}"#;
    assert_eq!(
        gx_front::lower::ability::cost(&json(one)).err().as_deref(),
        Some("shape:cost choice")
    );
}
