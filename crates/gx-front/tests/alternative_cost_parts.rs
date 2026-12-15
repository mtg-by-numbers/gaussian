//! Lowering of empty (`{0}`), `Sacrifice`, `Discard`, `Life`, and `Move`
//! alternative cost parts in `gx-front::lower::casting::alternative`
//! (CR 118.3, 118.9, 601.2b, 601.2h; #4073).

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::casting;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{CostPart, ManaCost};
use gx_ir::effect::Destination;
use gx_ir::filter::{
    CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Supertype, Zone,
};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lowered_armed(s: &str) -> Casting {
    let v = json(s);
    let (res, ledger) = fields::armed(&v, || casting::ability(&v));
    let Some(Ok(Ability::Casting(c))) = res else {
        panic!("expected casting ability, got: {res:?}");
    };
    assert!(
        ledger.unread(&v).is_empty(),
        "unread fields: {:?}",
        ledger.unread(&v)
    );
    *c
}

fn refusal(s: &str) -> String {
    match casting::ability(&json(s)) {
        Some(Err(e)) => e,
        other => panic!("expected refusal, got: {other:?}"),
    }
}

/// CR 118.3, 118.9, 601.2b: empty (`{0}`), sacrifice, discard, life, and move
/// (battlefield bounce/exile, hand exile, graveyard exile/return) alternative
/// cost parts lower with optional mana parts and full `fields::armed` coverage.
#[test]
fn empty_sacrifice_discard_life_and_move_alternative_costs_lower() {
    // Empty ("without paying its mana cost").
    let Casting::AlternativeCost(free) = lowered_armed(r#"{"AlternativeCost":{"parts":[]}}"#)
    else {
        panic!("not alternative cost");
    };
    assert!(free.parts.is_empty());

    // Sacrifice a Mountain.
    let sac = r#"{"AlternativeCost":{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Mountain","kind":"Subtype"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]}}"#;
    let Casting::AlternativeCost(c) = lowered_armed(sac) else {
        panic!("not alternative cost");
    };
    assert_eq!(
        c.parts,
        vec![CostPart::Sacrifice {
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![Filter::Permanent, Filter::Subtype("Mountain".into())]),
            },
            count: 1,
        }]
    );

    // Discard a Swamp card.
    let disc = r#"{"AlternativeCost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"args":"Swamp","kind":"Subtype"},"random":false}}]}}"#;
    let Casting::AlternativeCost(c) = lowered_armed(disc) else {
        panic!("not alternative cost");
    };
    assert_eq!(
        c.parts,
        vec![CostPart::Discard {
            count: 1,
            filter: Filter::Subtype("Swamp".into()),
            random: false,
        }]
    );

    // Pay 4 life.
    let life = r#"{"AlternativeCost":{"parts":[{"Life":{"args":4,"kind":"Constant"}}]}}"#;
    let Casting::AlternativeCost(c) = lowered_armed(life) else {
        panic!("not alternative cost");
    };
    assert_eq!(c.parts, vec![CostPart::PayLife(Num::Fixed(4))]);

    // {1}, return a basic land you control to its owner's hand.
    let mana_bounce = r#"{"AlternativeCost":{"parts":[{"Mana":[{"Generic":1}]},{"Move":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":"Basic","kind":"Supertype"},{"args":"Land","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}]}}]}}"#;
    let Casting::AlternativeCost(c) = lowered_armed(mana_bounce) else {
        panic!("not alternative cost");
    };
    assert_eq!(
        c.parts,
        vec![
            CostPart::Mana(ManaCost {
                generic: 1,
                ..ManaCost::default()
            }),
            CostPart::Move {
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Permanent,
                        Filter::AllOf(vec![
                            Filter::Supertype(Supertype::Basic),
                            Filter::Type(CardType::Land),
                            Filter::Controller(Relation::You),
                        ]),
                    ]),
                },
                count: 1,
                to: Destination::Hand,
            },
        ]
    );

    // Exile two white cards from your hand.
    let ex_hand = r#"{"AlternativeCost":{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"args":2,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"White","kind":"Color"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}}]}}]}}"#;
    let Casting::AlternativeCost(c) = lowered_armed(ex_hand) else {
        panic!("not alternative cost");
    };
    assert_eq!(
        c.parts,
        vec![CostPart::Move {
            set: ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: Filter::AllOf(vec![Filter::Card, Filter::Colour(Colour::W)]),
            },
            count: 2,
            to: Destination::Exile,
        }]
    );

    // {1}{W}, exile a creature card from your graveyard.
    let ex_gy = r#"{"AlternativeCost":{"parts":[{"Mana":[{"Generic":1},{"Color":"White"}]},{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}]}}"#;
    let Casting::AlternativeCost(c) = lowered_armed(ex_gy) else {
        panic!("not alternative cost");
    };
    assert_eq!(
        c.parts,
        vec![
            CostPart::Mana(ManaCost {
                generic: 1,
                pips: [1, 0, 0, 0, 0, 0],
                ..ManaCost::default()
            }),
            CostPart::Move {
                set: ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
                },
                count: 1,
                to: Destination::Exile,
            },
        ]
    );
}

/// Out-of-scope alternative cost parts (a second non-mana part, random discard,
/// zero-count sacrifice/discard, source sacrifice/move, non-fixed life, or an
/// unsupported part kind) stay refused by `shape:alternative cost parts`.
#[test]
fn unsupported_alternative_cost_parts_stay_refused() {
    let cases = [
        // Two non-mana parts: Life + Move.
        r#"{"AlternativeCost":{"parts":[{"Life":{"args":1,"kind":"Constant"}},{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Blue","kind":"Color"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}}]}}]}}"#,
        // Two non-mana parts: Discard + Discard.
        r#"{"AlternativeCost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"args":"Island","kind":"Subtype"},"random":false}},{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]}}"#,
        // Two non-mana parts: ChangeTapState + Sacrifice.
        r#"{"AlternativeCost":{"parts":[{"ChangeTapState":{"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"Any"}}}}],"symbol":false,"tapped":true}},{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]}}"#,
        // Random discard.
        r#"{"AlternativeCost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":true}}]}}"#,
        // Zero-count sacrifice and discard.
        r#"{"AlternativeCost":{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":0,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]}}"#,
        r#"{"AlternativeCost":{"parts":[{"Discard":{"count":{"args":0,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]}}"#,
        // Self sacrifice and self move.
        r#"{"AlternativeCost":{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"kind":"One","args":{"kind":"Source"}}}}]}}"#,
        r#"{"AlternativeCost":{"parts":[{"Move":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"selections":[{"choose":null,"objects":{"kind":"One","args":{"kind":"Source"}}}]}}]}}"#,
        // Non-fixed life payment.
        r#"{"AlternativeCost":{"parts":[{"Life":{"kind":"AnnouncedX"}}]}}"#,
        // Negative life payment.
        r#"{"AlternativeCost":{"parts":[{"Life":{"args":-1,"kind":"Constant"}}]}}"#,
        // Unsupported part kind.
        r#"{"AlternativeCost":{"parts":[{"ManaFromTreasure":[{"Color":"Red"}]}]}}"#,
    ];
    for x in cases {
        assert_eq!(refusal(x), "shape:alternative cost parts", "{x}");
    }
}

/// CR 118.3, 118.9, 601.2b, 601.2h: representative sole-blocker release faces
/// lower through `Index::open`, while multi-leg out-of-scope faces stay refused.
#[test]
fn release_alternative_cost_parts_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("alternative_cost_parts: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for (id, needle) in [
        ("02f5ceb4-8b9c-4107-972b-6eec365c4a6c", "Sacrifice"),
        ("0456ec64-2c81-4763-a352-8ff64a4c3d6b", "parts: []"),
        ("05079cee-b190-42d7-b59f-130cb545cab7", "Discard"),
        ("1499af11-274f-4f8d-b0b6-20e1693ebab7", "Move"),
        ("155f14dd-1516-4b9f-ae39-0a6172c69a66", "Move"),
        ("16d8ee99-8ec8-429f-9ba7-818a74b6f910", "Move"),
        ("324824cb-f938-401c-b9b5-d8908b431ef0", "PayLife"),
        ("475099d9-4743-420a-ada8-3932f5ef9e82", "PayLife"),
        ("b6b4c459-9c8b-4b95-8706-05d972b8daea", "Move"),
        ("d6d7faa8-ecc9-408b-9c46-a0f62c74f567", "Discard"),
        ("e36f4649-934d-4e8a-bd5f-39f164ea6937", "RevealHand"),
        ("e88de17c-086d-4e2a-b5b2-2f9f57ca7c0f", "Move"),
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(
            dbg.contains("AlternativeCost") && dbg.contains(needle),
            "{id}: expected AlternativeCost + {needle} in {dbg}"
        );
    }
    for id in [
        "7dde4eb6-e9d7-4259-abc2-3af738e0f00f",
        "956381ba-6d37-4a8a-846c-bad79222dbee",
        "be465805-1a37-4212-acf1-5dfec890b338",
    ] {
        assert!(
            ix.lower_one(id).expect("lookup ok").is_none(),
            "{id} should stay refused"
        );
    }
}

#[test]
fn reveal_hand_cost_part_lowers_and_refuses_other_player_actions() {
    const REVEAL_HAND: &str = r#"{"PlayerAction":{"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}},"kind":"Reveal"},"result":4294967295},"kind":"Effect"}]},"player":{"kind":"AbilityController"}}}"#;
    let Casting::AlternativeCost(c) = lowered_armed(&format!(
        r#"{{"AlternativeCost":{{"parts":[{REVEAL_HAND}]}}}}"#
    )) else {
        panic!("expected AlternativeCost");
    };
    assert_eq!(c.parts, vec![CostPart::RevealHand]);

    let Casting::AdditionalCost(c) = lowered_armed(&format!(
        r#"{{"AdditionalCost":{{"cost":{{"parts":[{REVEAL_HAND}]}},"optional":false,"repetition":"Once"}}}}"#
    )) else {
        panic!("expected AdditionalCost");
    };
    assert_eq!(c.parts, vec![CostPart::RevealHand]);

    let ab = json(&format!(
        r#"{{"kind":"Casting","args":{{"If":{{"condition":{{"args":{{"left":{{"args":{{"args":{{"filter":{{"args":"Land","kind":"CardType"}},"kind":"Card","scope":{{"Players":{{"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"zone":"Hand"}}}}}},"kind":"Zone"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"Equal","value":{{"args":0,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"rule":{{"AlternativeCost":{{"parts":[{REVEAL_HAND}]}}}}}}}}}}"#
    ));
    assert!(gx_front::lower::lanes::exempt(
        &ab,
        "CostPart::PlayerAction"
    ));
    assert!(gx_front::lower::lanes::exempt(&ab, "Operation::Reveal"));
    assert!(!gx_front::lower::lanes::exempt(&ab, "Operation::LookAt"));

    // Filtered hand or opponent hand must stay refused and unexempted.
    let filtered = r#"{"AlternativeCost":{"parts":[{"PlayerAction":{"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"filter":{"args":"Land","kind":"CardType"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}},"kind":"Reveal"},"result":4294967295},"kind":"Effect"}]},"player":{"kind":"AbilityController"}}}]}}"#;
    assert_eq!(refusal(filtered), "shape:alternative cost parts");
    let opp = json(
        r#"{"kind":"Casting","args":{"AlternativeCost":{"parts":[{"PlayerAction":{"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"zone":"Hand"}}},"kind":"Zone"}},"kind":"Reveal"},"result":4294967295},"kind":"Effect"}]},"player":{"kind":"AbilityController"}}}]}}}"#,
    );
    assert!(!gx_front::lower::lanes::exempt(
        &opp,
        "CostPart::PlayerAction"
    ));
}
