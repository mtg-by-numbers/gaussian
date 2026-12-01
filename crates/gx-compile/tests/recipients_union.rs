//! `Recipients::Union` lowering (CR 120.2, 122.1, 608.2c): expands a union of
//! damage or counter recipients into one effect per arm.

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
fn deal_damage_union_of_creatures_and_players_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": ["X", {"Color": "Red"}]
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
                                        "amount": {"kind": "AnnouncedX"},
                                        "preventable": true,
                                        "recipients": {
                                            "kind": "Union",
                                            "args": [
                                                {
                                                    "kind": "Objects",
                                                    "args": {
                                                        "kind": "Zone",
                                                        "args": {
                                                            "scope": {"Shared": "Battlefield"},
                                                            "kind": "Permanent",
                                                            "filter": {
                                                                "kind": "AllOf",
                                                                "args": [
                                                                    {"kind": "CardType", "args": "Creature"},
                                                                    {"kind": "Not", "args": {"kind": "HasKeyword", "args": {"kind": "Flying"}}}
                                                                ]
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "kind": "Players",
                                                    "args": {"kind": "All"}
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
    let card = lower::lower(&f).expect("union damage lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell ability");
    };
    assert_eq!(body.effects.len(), 2);
    assert!(matches!(body.effects[0], Effect::Damage { .. }));
    assert!(matches!(body.effects[1], Effect::Damage { .. }));
    let row = layout::compile(&card, &Subtypes::default()).expect("union damage compiles");
    assert!(!row.ops.is_empty());
}

#[test]
fn deal_damage_union_of_target_and_controller_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "Red"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "slot": 0,
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                            "filter": {"kind": "CardType", "args": "Creature"},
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
                                        "amount": {"kind": "Constant", "args": 2},
                                        "preventable": true,
                                        "recipients": {
                                            "kind": "Union",
                                            "args": [
                                                {"kind": "Targets", "args": 0},
                                                {
                                                    "kind": "Players",
                                                    "args": {
                                                        "kind": "One",
                                                        "args": {
                                                            "kind": "ControllerOf",
                                                            "args": {"kind": "Target", "args": {"slot": 0, "index": 0}}
                                                        }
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
    let card = lower::lower(&f).expect("target + controller damage lowers");
    let row =
        layout::compile(&card, &Subtypes::default()).expect("target + controller damage compiles");
    assert_eq!(row.targets.len(), 1);
}

#[test]
fn put_counters_union_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Green"}]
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
                                "filter": {"kind": "CardType", "args": "Creature"},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            },
                            {
                                "slot": 1,
                                "count": {"Exactly": {"kind": "Constant", "args": 1}},
                                "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                                "filter": {"kind": "CardType", "args": "Creature"},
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
                                    "kind": "PutCounters",
                                    "args": {
                                        "placements": [{
                                            "selection": null,
                                            "kind": {"PowerToughness": [1, 1]},
                                            "amount": {"kind": "Constant", "args": 1},
                                            "recipients": {
                                                "kind": "Union",
                                                "args": [
                                                    {"kind": "Targets", "args": 0},
                                                    {"kind": "Targets", "args": 1}
                                                ]
                                            }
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
    let card = lower::lower(&f).expect("union counters lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell ability");
    };
    assert_eq!(body.effects.len(), 2);
    assert!(matches!(body.effects[0], Effect::AddCounters { .. }));
    assert!(matches!(body.effects[1], Effect::AddCounters { .. }));
    let row = layout::compile(&card, &Subtypes::default()).expect("union counters compiles");
    assert_eq!(row.targets.len(), 2);
}

#[test]
fn empty_union_refuses() {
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
                                        "amount": {"kind": "Constant", "args": 1},
                                        "preventable": true,
                                        "recipients": {"kind": "Union", "args": []}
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
