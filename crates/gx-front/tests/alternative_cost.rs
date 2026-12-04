//! The alternative cost family (`gx_front::lower::casting`): a cost of mana
//! and a tap that its controller may pay instead of the mana cost lowers to
//! `Casting::AlternativeCost` (CR 601.2b, 118.9); a part that is not mana or a
//! tap, and a tap that is not one "exactly n", are refused by shape.
//!
//! The release's own body is the subject: `{W}` or tap four untapped
//! creatures you control with flying.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::casting;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{CostPart, ManaCost};
use gx_ir::filter::{ObjSet, Zone};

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

/// The release's alternative cost: `{W}` or tap four untapped creatures you
/// control with flying.
const RELEASE: &str = r#"{"AlternativeCost":{"parts":[{"Mana":[{"Color":"White"}]},{"ChangeTapState":{"selections":[{"choose":{"Exactly":{"kind":"Constant","args":4}},"objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Flying"},"kind":"HasKeyword"},{"args":{"kind":"Tapped"},"kind":"Not"}]}}}}],"symbol":false,"tapped":true}}]}}"#;

const ONE_GENERIC: &str = r#"{"AlternativeCost":{"parts":[{"Mana":[{"Generic":1}]}]}}"#;

#[test]
fn casting_registers_its_kinds() {
    assert!(casting::KINDS.contains(&"CastingRule::AlternativeCost"));
    assert_eq!(casting::VERSION, "casting/3");
}

/// CR 601.2b, 118.9: the release's `{W}` or tap four untapped creatures you
/// control with flying lowers to its two parts.
#[test]
fn an_alternative_cost_of_mana_and_a_tap_lowers() {
    let c = lowered(RELEASE);
    let Casting::AlternativeCost(cost) = c else {
        panic!("not an alternative cost: {c:?}");
    };
    let [mana, tap] = cost.parts.as_slice() else {
        panic!("two parts: {:?}", cost.parts);
    };
    assert_eq!(
        *mana,
        CostPart::Mana(ManaCost {
            pips: [1, 0, 0, 0, 0, 0],
            ..ManaCost::default()
        })
    );
    let CostPart::TapUntapped { count, set } = tap else {
        panic!("not a tap: {tap:?}");
    };
    assert_eq!(*count, 4);
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        ..
    } = set
    else {
        panic!("not a battlefield set: {set:?}");
    };
}

/// CR 601.2b: a mana-only alternative cost lowers with no tap part.
#[test]
fn a_mana_only_alternative_cost_lowers() {
    let Casting::AlternativeCost(cost) = lowered(ONE_GENERIC) else {
        panic!("not an alternative cost");
    };
    assert_eq!(cost.parts.len(), 1);
    assert!(matches!(cost.parts[0], CostPart::Mana(_)));
}

/// A part that is neither mana nor a tap is refused by shape.
#[test]
fn an_alternative_cost_with_another_part_is_refused() {
    let sac = r#"{"AlternativeCost":{"parts":[{"Mana":[{"Color":"White"}]},{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"kind":"Any"}}}]}}"#;
    assert_eq!(refusal(sac), "shape:alternative cost parts");
}

/// A tap that is not one "exactly n" of a set is refused by shape.
#[test]
fn an_alternative_cost_tap_that_is_not_exactly_n_is_refused() {
    let any = r#"{"AlternativeCost":{"parts":[{"ChangeTapState":{"selections":[{"choose":"AnyNumber","objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"Any"}}}}],"symbol":false,"tapped":true}}]}}"#;
    assert_eq!(refusal(any), "shape:alternative cost taps");
    let untap = r#"{"AlternativeCost":{"parts":[{"ChangeTapState":{"selections":[{"choose":{"Exactly":{"kind":"Constant","args":1}},"objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"Any"}}}}],"symbol":false,"tapped":false}}]}}"#;
    assert_eq!(refusal(untap), "shape:alternative cost taps");
}
