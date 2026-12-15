//! Flashback costs with non-mana legs (#2913 slice C, CR 702.34a, 118.3):
//! optional mana beside one fixed life payment, battlefield sacrifice,
//! non-random discard, tap of untapped permanents you control, or supported
//! zone move lowers to `FlashCost::Cost`; zero/X amounts, random discard,
//! two non-mana legs, or >2 parts keep `shape:flashback cost`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::casting;
use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, Relation, Zone};
use gx_ir::value::Value as V;

const OWNER: &str = r#"{"args":{"kind":"Source"},"kind":"OwnerOf"}"#;
const REQUIRE: &str = r#"{"args":[{"args":"Instant","kind":"CardType"},{"args":"Sorcery","kind":"CardType"}],"kind":"AnyOf"}"#;
const TWO_RED: &str = r#"{"Mana":[{"Generic":2},{"Color":"Red"}]}"#;
const LIFE_3: &str = r#"{"Life":{"args":3,"kind":"Constant"}}"#;
const SAC_MTN: &str = r#"{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Mountain","kind":"Subtype"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}"#;
const SAC_3_CR: &str = r#"{"Sacrifice":{"choose":{"Exactly":{"args":3,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}"#;
const TAP_W_CR: &str = r#"{"ChangeTapState":{"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":"White","kind":"Color"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Tapped"},"kind":"Not"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}],"symbol":false,"tapped":true}}"#;
const DISCARD_1: &str =
    r#"{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}"#;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn flashback(parts: &str) -> String {
    format!(
        r#"{{"Permission":{{"cost":{{"parts":[{parts}]}},"from":{{"Players":{{"players":{{"args":{OWNER},"kind":"One"}},"zone":"Graveyard"}}}},"leave_stack":"Exile","origin":"Flashback","player":{OWNER},"require":{REQUIRE}}}}}"#
    )
}

fn lowered(parts: &str) -> Casting {
    match casting::ability(&json(&flashback(parts))) {
        Some(Ok(Ability::Casting(c))) => *c,
        other => panic!("not a casting ability: {other:?}"),
    }
}

fn refusal(parts: &str) -> String {
    match casting::ability(&json(&flashback(parts))) {
        Some(Err(e)) => e,
        other => panic!("not refused: {other:?}"),
    }
}

/// "Flashback {2}{R}, Pay 3 life", the parts in either order.
#[test]
fn a_flashback_with_life_beside_the_mana_lowers() {
    let want = Casting::Flashback(FlashCost::Cost(Box::new(Cost {
        parts: vec![
            CostPart::Mana(ManaCost {
                pips: [0, 0, 0, 1, 0, 0],
                generic: 2,
                ..Default::default()
            }),
            CostPart::PayLife(V::Fixed(3)),
        ],
    })));
    assert_eq!(lowered(&format!("{TWO_RED},{LIFE_3}")), want);
    assert_eq!(lowered(&format!("{LIFE_3},{TWO_RED}")), want);
}

/// Non-mana flashback legs (sacrifice, tap untapped, discard, life) lower
/// alone or beside a mana part (CR 702.34a, 118.3).
#[test]
fn non_mana_flashback_costs_lower() {
    assert_eq!(
        lowered(SAC_MTN),
        Casting::Flashback(FlashCost::Cost(Box::new(Cost {
            parts: vec![CostPart::Sacrifice {
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Permanent,
                        Filter::Subtype("Mountain".into()),
                    ]),
                },
                count: 1,
            }],
        })))
    );
    assert_eq!(
        lowered(SAC_3_CR),
        Casting::Flashback(FlashCost::Cost(Box::new(Cost {
            parts: vec![CostPart::Sacrifice {
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Permanent,
                        Filter::Type(CardType::Creature),
                    ]),
                },
                count: 3,
            }],
        })))
    );
    assert_eq!(
        lowered(TAP_W_CR),
        Casting::Flashback(FlashCost::Cost(Box::new(Cost {
            parts: vec![CostPart::TapUntapped {
                count: 1,
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Permanent,
                        Filter::AllOf(vec![
                            Filter::Type(CardType::Creature),
                            Filter::Colour(Colour::W),
                            Filter::Controller(Relation::You),
                        ]),
                    ]),
                },
            }],
        })))
    );
    assert_eq!(
        lowered(LIFE_3),
        Casting::Flashback(FlashCost::Cost(Box::new(Cost {
            parts: vec![CostPart::PayLife(V::Fixed(3))],
        })))
    );
    assert_eq!(
        lowered(&format!("{TWO_RED},{DISCARD_1}")),
        Casting::Flashback(FlashCost::Cost(Box::new(Cost {
            parts: vec![
                CostPart::Mana(ManaCost {
                    pips: [0, 0, 0, 1, 0, 0],
                    generic: 2,
                    ..Default::default()
                }),
                CostPart::Discard {
                    count: 1,
                    filter: Filter::Any,
                    random: false,
                },
            ],
        })))
    );
}

#[test]
fn a_flashback_with_an_unsupported_part_keeps_its_refusal() {
    let sac_x = r#"{"Sacrifice":{"choose":{"Exactly":{"kind":"AnnouncedX"}},"objects":{"args":{"filter":{"args":"Mountain","kind":"Subtype"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}"#;
    let rand_disc = r#"{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":true}}"#;
    for parts in [
        String::new(),
        format!(r#"{TWO_RED},{{"Life":{{"args":0,"kind":"Constant"}}}}"#),
        format!(r#"{TWO_RED},{{"Life":{{"kind":"AnnouncedX"}}}}"#),
        format!("{TWO_RED},{LIFE_3},{LIFE_3}"),
        format!("{SAC_MTN},{TAP_W_CR}"),
        format!("{TWO_RED},{sac_x}"),
        rand_disc.to_string(),
    ] {
        assert_eq!(refusal(&parts), "shape:flashback cost", "{parts}");
    }
}
