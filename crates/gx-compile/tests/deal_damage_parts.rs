//! `Operation::DealDamage` with `additional` parts (CR 120.2, 608.2c): a
//! multi-part damage operation expands into one `Effect::Damage` per part.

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
        meld: None,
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
                                    "kind": "DealDamage",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "preventable": true,
                                        "amount": {"kind": "Constant", "args": 3},
                                        "recipients": {"kind": "Targets", "args": 0},
                                        "rider": null,
                                        "additional": [
                                            {"amount": {"kind": "Constant", "args": 1}, "recipients": {"kind": "Players", "args": {"kind": "One", "args": {"kind": "AbilityController"}}}, "rider": null}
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
    let card = lower::lower(&f).expect("the damage parts lower");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell");
    };
    // One batch of two acts, each one batch of its one damage (CR 608.2f).
    let arm = |e: &Effect| match e {
        Effect::If { then, .. } => then.clone(),
        _ => panic!("expected a batch"),
    };
    let [one] = body.effects.as_slice() else {
        panic!("expected one batch")
    };
    let acts = arm(one);
    assert_eq!(acts.len(), 2);
    assert!(matches!(
        arm(&acts[0]).as_slice(),
        [Effect::Damage {
            amount: Num::Fixed(3),
            ..
        }]
    ));
    assert!(matches!(
        arm(&acts[1]).as_slice(),
        [Effect::Damage {
            amount: Num::Fixed(1),
            ..
        }]
    ));
    let row = layout::compile(&card, &Subtypes::default()).expect("the damage parts compile");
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
                                    "kind": "DealDamage",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "preventable": true,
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
                                        },
                                        "rider": null,
                                        "additional": [
                                            {
                                                "amount": {"kind": "Constant", "args": 1},
                                                "recipients": {"kind": "Players", "args": {"kind": "OpponentsOf", "args": {"kind": "AbilityController"}}},
                                                "rider": null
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
    let card = lower::lower(&f).expect("the sweep parts lower");
    let row = layout::compile(&card, &Subtypes::default()).expect("the sweep parts compile");
    assert!(!row.ops.is_empty());
}

#[test]
fn a_rider_on_a_damage_part_refuses() {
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
                                    "kind": "DealDamage",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "preventable": true,
                                        "amount": {"kind": "Constant", "args": 2},
                                        "recipients": {"kind": "Players", "args": {"kind": "OpponentsOf", "args": {"kind": "AbilityController"}}},
                                        "rider": null,
                                        "additional": [{
                                            "amount": {"kind": "Constant", "args": 1},
                                            "recipients": {"kind": "Players", "args": {"kind": "One", "args": {"kind": "AbilityController"}}},
                                            "rider": {"ExcessTo": {"kind": "AbilityController"}}
                                        }]
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    assert_eq!(
        lower::lower(&f).err().as_deref(),
        Some("shape:damage parts")
    );
}
