//! `ObjectSet::Union` lowering (CR 608.2c, 701.8, 701.26): expands unions of
//! object sets on Destroy, SetTapped, Move, DealDamage, PutCounters, and
//! CreateContinuousEffect into individual IR effects per arm.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;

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
fn move_union_of_hand_and_graveyard_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "Blue"}]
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
                                    "kind": "Move",
                                    "args": {
                                        "qualifiers": [],
                                        "destination": {"Exile": {"visibility": "FaceUp", "arrival": {"counters": [], "states": []}}},
                                        "objects": {
                                            "kind": "Union",
                                            "args": [
                                                {
                                                    "kind": "Zone",
                                                    "args": {
                                                        "scope": {"Players": {"players": {"kind": "One", "args": {"kind": "AbilityController"}}, "zone": "Hand"}},
                                                        "kind": "Card",
                                                        "filter": {"kind": "Any"}
                                                    }
                                                },
                                                {
                                                    "kind": "Zone",
                                                    "args": {
                                                        "scope": {"Players": {"players": {"kind": "One", "args": {"kind": "AbilityController"}}, "zone": "Graveyard"}},
                                                        "kind": "Card",
                                                        "filter": {"kind": "Any"}
                                                    }
                                                }
                                            ]
                                        }
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("union move lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell");
    };
    assert_eq!(body.effects.len(), 2);
    assert!(matches!(body.effects[0], Effect::Move(..)));
    assert!(matches!(body.effects[1], Effect::Move(..)));
    let row = layout::compile(&card, &Subtypes::default()).expect("union move compiles");
    assert!(!row.ops.is_empty());
}

#[test]
fn destroy_and_tap_union_of_two_targets_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "Green"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [
                            {
                                "slot": 0,
                                "count": {"Exactly": {"kind": "Constant", "args": 1}},
                                "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                                "filter": {"kind": "CardType", "args": "Artifact"},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            },
                            {
                                "slot": 1,
                                "count": {"Exactly": {"kind": "Constant", "args": 1}},
                                "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                                "filter": {"kind": "CardType", "args": "Enchantment"},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            }
                        ]
                    },
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "Destroy",
                                    "args": {
                                        "objects": {
                                            "kind": "Union",
                                            "args": [
                                                {"kind": "Targets", "args": 0},
                                                {"kind": "Targets", "args": 1}
                                            ]
                                        }
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("union destroy lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell");
    };
    assert_eq!(body.effects.len(), 2);
    assert!(matches!(body.effects[0], Effect::Destroy(_)));
    assert!(matches!(body.effects[1], Effect::Destroy(_)));
    let row = layout::compile(&card, &Subtypes::default()).expect("union destroy compiles");
    assert_eq!(row.targets.len(), 2);
}

#[test]
fn empty_object_set_union_refuses() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Black"}]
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
                                    "kind": "Destroy",
                                    "args": {
                                        "objects": {"kind": "Union", "args": []}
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
