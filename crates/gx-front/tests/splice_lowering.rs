//! The `SpliceOnto` mechanic (CR 702.47a) lowers to `Keyword::Splice` for one
//! subtype or one or more card types and a plain mana cost, and refuses
//! `engine:splice quality` or `engine:splice cost` otherwise.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::filter::{CardType, Filter};
use gx_front::ir::keyword::Keyword;
use gx_front::json::parse;
use gx_front::lower::mech;

const RED: &str = r#"{"parts":[{"Mana":[{"Color":"Red"}]}]}"#;

fn lower(filter: &str, cost: &str) -> Result<Ability, String> {
    let src = format!(
        r#"{{"kind":"Mechanic","args":{{"mechanic":"SpliceOnto","amount":null,"cost":{cost},"filter":{filter}}}}}"#
    );
    let v = parse(src.as_bytes()).expect("sample JSON parses");
    mech::ability(&v).expect("a mechanic ability")
}

#[test]
fn a_subtype_or_card_types_with_a_mana_cost_lower() {
    let arcane = lower(r#"{"kind":"Subtype","args":"Arcane"}"#, RED);
    let Ok(Ability::Keyword(Keyword::Splice { onto, .. })) = arcane else {
        panic!("{arcane:?}");
    };
    assert_eq!(*onto, Filter::Subtype("Arcane".to_owned()));
    let both = r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Instant"},{"kind":"CardType","args":"Sorcery"}]}"#;
    let Ok(Ability::Keyword(Keyword::Splice { onto, .. })) = lower(both, RED) else {
        panic!("instant or sorcery");
    };
    assert_eq!(
        *onto,
        Filter::AnyOf(vec![Filter::Type(CardType::Instant), Filter::Type(CardType::Sorcery)])
    );
}

#[test]
fn any_other_quality_refuses() {
    for f in [
        "null",
        r#"{"kind":"Anything","args":null}"#,
        r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Instant"},{"kind":"Subtype","args":"Arcane"}]}"#,
    ] {
        assert_eq!(lower(f, RED), Err("engine:splice quality".to_owned()), "{f}");
    }
}

const ARCANE: &str = r#"{"kind":"Subtype","args":"Arcane"}"#;

#[test]
fn a_cost_the_engine_does_not_pay_refuses() {
    for c in [
        "null",
        r#"{"parts":[]}"#,
        r#"{"parts":[{"PayLife":{"Fixed":2}}]}"#,
        r#"{"parts":[{"Mana":[{"Color":"Red"}]},{"Sacrifice":null},{"Sacrifice":null}]}"#,
    ] {
        assert_eq!(lower(ARCANE, c), Err("engine:splice cost".to_owned()), "{c}");
    }
}

/// The four non-mana parts a printed splice cost has (CR 702.47a, 601.2h),
/// as `gx-front` reads them from the card data.
#[test]
fn a_tap_a_sacrifice_a_return_and_an_exile_lower() {
    let tap = r#"{"parts":[{"ChangeTapState":{"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":"White","kind":"Color"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Tapped"},"kind":"Not"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}],"symbol":false,"tapped":true}}]}"#;
    let sac = r#"{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":2,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Mountain","kind":"Subtype"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]}"#;
    let back = r#"{"parts":[{"Move":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":"Blue","kind":"Color"},{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}]}}]}"#;
    let gone = r#"{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"args":4,"kind":"Constant"}},"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}]}"#;
    for c in [tap, sac, back, gone] {
        let got = lower(ARCANE, c);
        assert!(matches!(got, Ok(Ability::Keyword(Keyword::Splice { .. }))), "{c}: {got:?}");
    }
}

#[test]
fn splice_is_a_listed_mechanic() {
    assert!(mech::MECHANICS.contains(&"SpliceOnto"));
}
