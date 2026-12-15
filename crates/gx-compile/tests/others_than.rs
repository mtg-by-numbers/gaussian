//! `PlayerSet::OthersThan` lowering and compilation (CR 102.3, 115.1c):
//! in a free-for-all Commander game every player other than a player is an
//! opponent of that player.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, Players};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Relation};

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
fn controlled_by_others_than_you_lowers_to_opponent_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "Blue"}]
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
                            "filter": {
                                "kind": "AllOf",
                                "args": [
                                    {"kind": "CardType", "args": "Creature"},
                                    {
                                        "kind": "ControlledBy",
                                        "args": {
                                            "kind": "OthersThan",
                                            "args": {"kind": "AbilityController"}
                                        }
                                    }
                                ]
                            },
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
                                    "kind": "Move",
                                    "args": {
                                        "qualifiers": [],
                                        "destination": {"OwnersHand": {"counters": [], "states": []}},
                                        "objects": {"kind": "Targets", "args": 0}
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("others-than filter lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell");
    };
    assert_eq!(
        body.targets[0].filter,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ])
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("others-than filter compiles");
    assert_eq!(row.targets.len(), 1);
}

#[test]
fn effect_and_target_on_others_than_you_lower_and_compile() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "Black"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "slot": 0,
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "kind": "Player",
                            "filter": {"kind": "Any"},
                            "chooser": null,
                            "constraints": [],
                            "distribute": null,
                            "players": {
                                "kind": "OthersThan",
                                "args": {"kind": "AbilityController"}
                            }
                        }]
                    },
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "LoseLife",
                                    "args": {
                                        "amount": {"kind": "Constant", "args": 2},
                                        "players": {
                                            "kind": "OthersThan",
                                            "args": {"kind": "AbilityController"}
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
    let card = lower::lower(&f).expect("others-than player set lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell");
    };
    assert_eq!(body.targets[0].players, Players::Opponents);
    assert!(matches!(
        body.effects[0],
        Effect::LoseLife(PlayerSet::Opponents(PlayerRef::You), _)
    ));
    let row = layout::compile(&card, &Subtypes::default()).expect("others-than player compiles");
    assert_eq!(row.targets.len(), 1);
}

#[test]
fn others_than_unknown_player_ref_still_refuses() {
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
                                    "kind": "LoseLife",
                                    "args": {
                                        "amount": {"kind": "Constant", "args": 1},
                                        "players": {
                                            "kind": "OthersThan",
                                            "args": {"kind": "ActivePlayer"}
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
    assert!(lower::lower(&f).is_err());
}
