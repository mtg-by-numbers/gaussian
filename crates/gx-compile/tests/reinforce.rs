//! `Mechanic::Reinforce` lowering and compilation (CR 702.77a, 702.77b):
//! expands Reinforce N—[cost] into a hand-scoped activated ability that
//! discards the card to put N +1/+1 counters on target creature.

gx_alloc::install!();

use gx_compile::cycling::{self, CYCLING, HAND, REINFORCE};
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::effect::{Counter, Effect, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::scoped::ScopeZone;
use gx_ir::value::Value as Num;

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: v,
    }
}

#[test]
fn reinforce_lowers_to_hand_scoped_ability_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Goblin"],
                "mana_cost": [{"Generic": 1}, {"Color": "Red"}],
                "power_toughness": [1, 1]
            },
            "abilities": [{
                "kind": "WithPresentation",
                "args": {
                    "label": null,
                    "reminder": true,
                    "ability": {
                        "kind": "Mechanic",
                        "args": {
                            "mechanic": "Reinforce",
                            "amount": {"kind": "Constant", "args": 2},
                            "cost": {"parts": [{"Mana": [{"Generic": 1}, {"Color": "Green"}]}]},
                            "filter": null
                        }
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("reinforce lowers");
    assert_eq!(card.abilities.len(), 1);
    let Ability::Scoped(scoped) = &card.abilities[0] else {
        panic!("expected scoped ability");
    };
    assert_eq!(scoped.zone, ScopeZone::Hand);
    assert!(!scoped.cycling);
    assert!(scoped.reinforce);
    let Ability::Activated { cost, limits, body } = &scoped.ability else {
        panic!("expected activated ability");
    };
    assert!(!limits.sorcery);
    assert!(matches!(cost.parts[0], CostPart::Mana(_)));
    assert_eq!(
        cost.parts[1],
        CostPart::Discard {
            count: 1,
            filter: Filter::SameObject(ObjRef::Source),
            random: false,
        }
    );
    assert_eq!(body.targets.len(), 1);
    assert_eq!(body.targets[0].kind, TargetKind::Object(Zone::Battlefield));
    assert_eq!(body.targets[0].filter, Filter::Type(CardType::Creature));
    assert_eq!(
        body.effects,
        vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Target(0)),
            counter: Counter::PlusOne,
            count: Num::Fixed(2),
        }]
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("reinforce compiles");
    assert_eq!(row.abilities.len(), 1);
    assert_eq!(row.abilities[0].zone, HAND | REINFORCE);
    assert_eq!(row.abilities[0].zone & CYCLING, 0);
    assert_eq!(cycling::hand_mask(&row.abilities), 1);
    assert!(!cycling::graveyard_any(&row.abilities));
    // CR 702.77b: reinforce exists in every zone (`Program::printed_abilities`).
    assert_eq!(
        cycling::printed_mask(&row.abilities),
        gx_prog::filter::atom::printed::REINFORCE
    );
    assert_eq!(row.abilities[0].targets.len(), 1);
    // CR 903.4: colour identity includes both {R} (bit 3) and {G} (bit 4).
    assert_eq!(row.identity, (1 << 3) | (1 << 4));
}

#[test]
fn reinforce_with_non_constant_amount_or_x_cost_refuses() {
    let x_amount = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Elf"],
                "mana_cost": [{"Color": "Green"}],
                "power_toughness": [1, 1]
            },
            "abilities": [{
                "kind": "Mechanic",
                "args": {
                    "mechanic": "Reinforce",
                    "amount": {"kind": "AnnouncedX"},
                    "cost": {"parts": [{"Mana": [{"Color": "Green"}]}]},
                    "filter": null
                }
            }]
        }"#,
    );
    assert_eq!(
        lower::lower(&x_amount).unwrap_err(),
        "engine:mechanic Reinforce"
    );

    let x_cost = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Elf"],
                "mana_cost": [{"Color": "Green"}],
                "power_toughness": [1, 1]
            },
            "abilities": [{
                "kind": "Mechanic",
                "args": {
                    "mechanic": "Reinforce",
                    "amount": {"kind": "Constant", "args": 1},
                    "cost": {"parts": [{"Mana": ["X", {"Color": "Green"}]}]},
                    "filter": null
                }
            }]
        }"#,
    );
    assert_eq!(
        lower::lower(&x_cost).unwrap_err(),
        "engine:mechanic Reinforce"
    );
}

#[test]
fn printed_mask_distinguishes_plain_cycling_and_reinforce() {
    use gx_compile::layout::AbilityRow;
    use gx_prog::filter::atom::printed;
    let row_with = |zone| AbilityRow {
        zone,
        ..AbilityRow::default()
    };
    assert_eq!(cycling::printed_mask(&[row_with(HAND)]), 0);
    assert_eq!(
        cycling::printed_mask(&[row_with(HAND | CYCLING)]),
        printed::CYCLING
    );
    assert_eq!(
        cycling::printed_mask(&[row_with(HAND | REINFORCE)]),
        printed::REINFORCE
    );
    assert_eq!(
        cycling::printed_mask(&[row_with(HAND | CYCLING), row_with(HAND | REINFORCE)]),
        printed::CYCLING | printed::REINFORCE
    );
    assert!(!cycling::graveyard_any(&[row_with(HAND | REINFORCE)]));
}
