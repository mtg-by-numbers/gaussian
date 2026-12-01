//! `Operation::DealDamageParts` lowering (CR 120.2, 608.2c): expands a
//! multi-part damage operation into one `Effect::Damage` per part.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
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
fn deal_damage_parts_target_and_self_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Red"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "slot": 0,
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "kind": "DamageRecipient",
                            "filter": {"kind": "Any"},
                            "chooser": null,
                            "constraints": [],
                            "distribute": null,
                            "players": null
                        }]
                    },
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "DealDamageParts",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "preventable": true,
                                        "parts": [
                                            {"amount": {"kind": "Constant", "args": 3}, "recipients": {"kind": "Targets", "args": 0}},
                                            {"amount": {"kind": "Constant", "args": 1}, "recipients": {"kind": "Players", "args": {"kind": "One", "args": {"kind": "AbilityController"}}}}
                                        ]
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("DealDamageParts lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell");
    };
    assert_eq!(body.effects.len(), 2);
    assert!(matches!(
        body.effects[0],
        Effect::Damage {
            amount: Num::Fixed(3),
            ..
        }
    ));
    assert!(matches!(
        body.effects[1],
        Effect::Damage {
            amount: Num::Fixed(1),
            ..
        }
    ));
    let row = layout::compile(&card, &Subtypes::default()).expect("DealDamageParts compiles");
    assert_eq!(row.targets.len(), 1);
    assert!(!row.ops.is_empty());
}

#[test]
fn deal_damage_parts_objects_and_players_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "Red"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "DealDamageParts",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "preventable": true,
                                        "parts": [
                                            {
                                                "amount": {"kind": "Constant", "args": 2},
                                                "recipients": {
                                                    "kind": "Objects",
                                                    "args": {
                                                        "kind": "Zone",
                                                        "args": {
                                                            "scope": {"Shared": "Battlefield"},
                                                            "kind": "Permanent",
                                                            "filter": {"kind": "CardType", "args": "Creature"}
                                                        }
                                                    }
                                                }
                                            },
                                            {
                                                "amount": {"kind": "Constant", "args": 1},
                                                "recipients": {"kind": "Players", "args": {"kind": "OpponentsOf", "args": {"kind": "AbilityController"}}}
                                            }
                                        ]
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("DealDamageParts sweep lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("DealDamageParts sweep compiles");
    assert!(!row.ops.is_empty());
}

#[test]
fn empty_or_unpreventable_damage_parts_refuses() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Red"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "DealDamageParts",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "preventable": true,
                                        "parts": []
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    assert!(lower::lower(&f).is_err());
}
