//! `Mechanic::Soulshift` lowering and compilation (CR 702.46a, 702.46b):
//! expands Soulshift N into a dies trigger targeting a Spirit card with mana
//! value N or less in your graveyard to optionally return to your hand.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Destination, Effect, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Prop, Relation, Zone};
use gx_ir::value::{Cmp, Value as Num};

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
        meld: None,
        card: v,
    }
}

#[test]
fn soulshift_constant_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Spirit"],
                "mana_cost": [{"Generic": 3}, {"Color": "White"}],
                "power_toughness": [2, 2]
            },
            "abilities": [{
                "kind": "WithPresentation",
                "args": {
                    "label": null,
                    "reminder": true,
                    "ability": {
                        "kind": "Mechanic",
                        "args": {
                            "mechanic": "Soulshift",
                            "amount": {"kind": "Constant", "args": 3},
                            "cost": null,
                            "filter": null
                        }
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("soulshift lowers");
    assert_eq!(card.abilities.len(), 1);
    let Ability::Triggered { event, body } = &card.abilities[0] else {
        panic!("expected triggered ability");
    };
    assert_eq!(
        *event,
        TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        }
    );
    assert_eq!(body.targets.len(), 1);
    assert_eq!(body.targets[0].kind, TargetKind::Object(Zone::Graveyard));
    assert_eq!(
        body.targets[0].filter,
        Filter::AllOf(vec![
            Filter::Owner(Relation::You),
            Filter::Subtype("Spirit".to_owned()),
            Filter::Compare(Prop::ManaValue, Cmp::Le, Num::Fixed(3)),
        ])
    );
    assert_eq!(
        body.effects,
        vec![Effect::May(vec![Effect::Move(
            ObjSet::One(ObjRef::Target(0)),
            Destination::Hand,
        )])]
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("soulshift compiles");
    assert_eq!(row.triggers.len(), 1);
    assert_eq!(row.triggers[0].targets.len(), 1);
}

#[test]
fn multiple_soulshift_instances_each_trigger_separately() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Spirit"],
                "mana_cost": [{"Generic": 4}, {"Color": "Green"}],
                "power_toughness": [3, 3]
            },
            "abilities": [
                {
                    "kind": "Mechanic",
                    "args": {
                        "mechanic": "Soulshift",
                        "amount": {"kind": "Constant", "args": 4},
                        "cost": null,
                        "filter": null
                    }
                },
                {
                    "kind": "Mechanic",
                    "args": {
                        "mechanic": "Soulshift",
                        "amount": {"kind": "Constant", "args": 4},
                        "cost": null,
                        "filter": null
                    }
                }
            ]
        }"#,
    );
    let card = lower::lower(&f).expect("double soulshift lowers");
    assert_eq!(card.abilities.len(), 2);
    let row = layout::compile(&card, &Subtypes::default()).expect("double soulshift compiles");
    assert_eq!(row.triggers.len(), 2);
}

#[test]
fn non_constant_soulshift_refuses() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Spirit"],
                "mana_cost": [{"Generic": 2}, {"Color": "Black"}],
                "power_toughness": [1, 1]
            },
            "abilities": [{
                "kind": "Mechanic",
                "args": {
                    "mechanic": "Soulshift",
                    "amount": {"kind": "AnnouncedX"},
                    "cost": null,
                    "filter": null
                }
            }]
        }"#,
    );
    assert_eq!(lower::lower(&f).unwrap_err(), "engine:mechanic Soulshift");
}
