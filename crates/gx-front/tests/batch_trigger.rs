//! Front-end lowering of "one or more" batch triggers (`EventSpec::Batch`,
//! `BatchPer::Whole`) and the event-group object set (`ObjectSet::EventGroup`,
//! CR 603.2c).

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::arith::Expr;
use gx_front::ir::effect::{Counter, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, Prop, Zone};
use gx_front::ir::value::Value;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

fn face(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("card json"),
    }
}

fn batch_card(event_json: &str, op_json: &str) -> FaceRec {
    face(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 2}}]
            }},
            "abilities": [{{
                "kind": "Triggered",
                "args": {{
                    "event": {event_json},
                    "body": {{
                        "instructions": [{{
                            "kind": "Effect",
                            "args": {{"operation": {op_json}}}
                        }}]
                    }}
                }}
            }}]
        }}"#
    ))
}

#[test]
fn lowers_whole_batch_dies_trigger_with_event_group_count() {
    let ev = r#"{
        "Batch": {
            "event": {
                "ZoneChange": {
                    "from": "Battlefield",
                    "to": "Graveyard",
                    "objects": {"kind": "CardType", "args": "Creature"}
                }
            },
            "per": "Whole",
            "count": null,
            "including": null
        }
    }"#;
    let op = r#"{
        "kind": "GainLife",
        "args": {
            "players": {"kind": "One", "args": {"kind": "AbilityController"}},
            "amount": {"kind": "CountObjects", "args": {"kind": "EventGroup"}}
        }
    }"#;
    let card = lower::lower(&batch_card(ev, op)).expect("batch trigger lowers");
    assert_eq!(card.abilities.len(), 1);
    match &card.abilities[0] {
        Ability::Triggered { event, body } => {
            assert_eq!(
                *event,
                TriggerEvent::Batch(Box::new(TriggerEvent::ZoneChange {
                    from: Some(Zone::Battlefield),
                    to: Zone::Graveyard,
                    objects: Filter::Type(CardType::Creature),
                }))
            );
            assert_eq!(body.effects.len(), 1);
            match &body.effects[0] {
                Effect::GainLife(_, Value::Count(set)) if **set == ObjSet::EventGroup => {}
                other => panic!("unexpected effect: {other:?}"),
            }
        }
        other => panic!("expected triggered ability, got {other:?}"),
    }
}

#[test]
fn lowers_whole_batch_enters_trigger_with_event_group_counters_and_sum() {
    let ev = r#"{
        "Batch": {
            "event": {
                "ZoneChange": {
                    "from": null,
                    "to": "Battlefield",
                    "objects": {"kind": "CardType", "args": "Creature"}
                }
            },
            "per": "Whole",
            "count": null,
            "including": null
        }
    }"#;
    let op = r#"{
        "kind": "PutCounters",
        "args": {
            "placements": [{
                "recipients": {"kind": "Objects", "args": {"kind": "EventGroup"}},
                "kind": {"PowerToughness": [1, 1]},
                "amount": {"kind": "Constant", "args": 1},
                "selection": null
            }]
        }
    }"#;
    let card = lower::lower(&batch_card(ev, op)).expect("enters batch lowers");
    match &card.abilities[0] {
        Ability::Triggered { event, body } => {
            assert!(matches!(
                event,
                TriggerEvent::Batch(inner)
                    if matches!(
                        **inner,
                        TriggerEvent::ZoneChange {
                            to: Zone::Battlefield,
                            ..
                        }
                    )
            ));
            match &body.effects[0] {
                Effect::AddCounters {
                    on: ObjSet::EventGroup,
                    counter: Counter::PlusOne,
                    count: Value::Fixed(1),
                } => {}
                other => panic!("unexpected effect: {other:?}"),
            }
        }
        other => panic!("unexpected ability: {other:?}"),
    }

    let sum_op = r#"{
        "kind": "GainLife",
        "args": {
            "players": {"kind": "One", "args": {"kind": "AbilityController"}},
            "amount": {
                "kind": "Aggregate",
                "args": {
                    "objects": {"kind": "EventGroup"},
                    "property": "Power",
                    "aggregation": "Sum"
                }
            }
        }
    }"#;
    let card = lower::lower(&batch_card(ev, sum_op)).expect("sum event group lowers");
    match &card.abilities[0] {
        Ability::Triggered { body, .. } => match &body.effects[0] {
            Effect::GainLife(_, Value::Expr(e))
                if **e == Expr::Sum(Prop::Power, ObjSet::EventGroup) => {}
            other => panic!("unexpected effect: {other:?}"),
        },
        other => panic!("unexpected ability: {other:?}"),
    }
}

#[test]
fn refuses_non_whole_batch_and_count_and_including_and_nested() {
    let op = r#"{
        "kind": "GainLife",
        "args": {
            "players": {"kind": "One", "args": {"kind": "AbilityController"}},
            "amount": {"kind": "Constant", "args": 1}
        }
    }"#;
    let base_inner = r#"{
        "ZoneChange": {
            "from": "Battlefield",
            "to": "Graveyard",
            "objects": {"kind": "CardType", "args": "Creature"}
        }
    }"#;

    for per in ["Subject", "Defender"] {
        let ev = format!(
            r#"{{"Batch":{{"event":{base_inner},"per":"{per}","count":null,"including":null}}}}"#
        );
        let err = lower::lower(&batch_card(&ev, op)).unwrap_err();
        assert_eq!(err, format!("BatchPer::{per}"));
    }

    let with_count = format!(
        r#"{{"Batch":{{"event":{base_inner},"per":"Whole","count":["AtLeast",{{"kind":"Constant","args":2}}],"including":null}}}}"#
    );
    assert!(
        lower::lower(&batch_card(&with_count, op))
            .unwrap_err()
            .contains("batch count")
    );

    let with_inc = format!(
        r#"{{"Batch":{{"event":{base_inner},"per":"Whole","count":null,"including":"Source"}}}}"#
    );
    assert!(
        lower::lower(&batch_card(&with_inc, op))
            .unwrap_err()
            .contains("batch including")
    );

    let nested = format!(
        r#"{{"Batch":{{"event":{{"Batch":{{"event":{base_inner},"per":"Whole","count":null,"including":null}}}},"per":"Whole","count":null,"including":null}}}}"#
    );
    assert!(
        lower::lower(&batch_card(&nested, op))
            .unwrap_err()
            .contains("nested batch")
    );
}
