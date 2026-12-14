//! `ObjectSet::Union` lowering (CR 608.2f, 701.8, 701.26): expands unions of
//! object sets on Destroy, SetTapped, Move, DealDamage, PutCounters, and
//! CreateContinuousEffect into one simultaneous batch (`BATCH_OPEN`..`BATCH_CLOSE`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_prog::op::{Instr, Opcode};

fn opcodes(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Opcode> {
    ops.iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect()
}

fn batch_arms(effects: &[Effect]) -> &[Effect] {
    assert_eq!(effects.len(), 1, "union lowers to one simultaneous batch");
    let Effect::If {
        then, otherwise, ..
    } = &effects[0]
    else {
        panic!("expected simultaneous batch wrapper, got {:?}", effects[0]);
    };
    assert!(otherwise.is_empty());
    then
}

fn assert_single_batch(ops: &[gx_prog::op::d02_ir_program_filters::Op]) {
    let mut codes = opcodes(ops);
    // `assemble_text` appends a sentinel `Op::ZERO` (`Ret`) past `RET`.
    while codes.last() == Some(&Opcode::Ret) {
        codes.pop();
    }
    assert_eq!(
        codes.iter().filter(|&&c| c == Opcode::BatchOpen).count(),
        1,
        "expected exactly one BATCH_OPEN, got {codes:?}"
    );
    assert_eq!(
        codes.iter().filter(|&&c| c == Opcode::BatchClose).count(),
        1,
        "expected exactly one BATCH_CLOSE, got {codes:?}"
    );
    assert_eq!(codes.first(), Some(&Opcode::BatchOpen), "{codes:?}");
    assert_eq!(codes.last(), Some(&Opcode::BatchClose), "{codes:?}");
}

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
    let arms = batch_arms(&body.effects);
    assert_eq!(arms.len(), 2);
    assert!(matches!(arms[0], Effect::Move(..)));
    assert!(matches!(arms[1], Effect::Move(..)));
    let row = layout::compile(&card, &Subtypes::default()).expect("union move compiles");
    assert_single_batch(&row.ops);
    assert_eq!(
        opcodes(&row.ops)
            .iter()
            .filter(|&&c| c == Opcode::ForEachObj)
            .count(),
        2
    );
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
    let arms = batch_arms(&body.effects);
    assert_eq!(arms.len(), 2);
    assert!(matches!(arms[0], Effect::Destroy(_)));
    assert!(matches!(arms[1], Effect::Destroy(_)));
    let row = layout::compile(&card, &Subtypes::default()).expect("union destroy compiles");
    assert_eq!(row.targets.len(), 2);
    assert_single_batch(&row.ops);
    assert_eq!(
        opcodes(&row.ops)
            .iter()
            .filter(|&&c| c == Opcode::Destroy)
            .count(),
        2
    );
}

#[test]
fn destroy_target_and_other_low_mv_creatures_shares_one_batch() {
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
                                    "kind": "Destroy",
                                    "args": {
                                        "objects": {
                                            "kind": "Union",
                                            "args": [
                                                {"kind": "Targets", "args": 0},
                                                {
                                                    "kind": "Zone",
                                                    "args": {
                                                        "scope": {"Shared": "Battlefield"},
                                                        "kind": "Permanent",
                                                        "filter": {
                                                            "kind": "AllOf",
                                                            "args": [
                                                                {"kind": "CardType", "args": "Creature"},
                                                                {"kind": "Not", "args": {"kind": "SameObject", "args": {"kind": "Target", "args": {"slot": 0, "index": 0}}}},
                                                                {"kind": "Property", "args": {"property": "ManaValue", "test": {"kind": "Compare", "args": {"comparison": "LessOrEqual", "value": {"kind": "Constant", "args": 2}}}}}
                                                            ]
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
    let card = lower::lower(&f).expect("target + zone destroy lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell");
    };
    assert_eq!(batch_arms(&body.effects).len(), 2);
    let row = layout::compile(&card, &Subtypes::default()).expect("target + zone destroy compiles");
    assert_single_batch(&row.ops);
    assert_eq!(
        opcodes(&row.ops),
        vec![
            Opcode::BatchOpen,
            Opcode::Load,
            Opcode::Destroy,
            Opcode::ForEachObj,
            Opcode::Eq,
            // The target's skip: `JUMP_IF_NOT` over it when the member is
            // another object, then `JUMP` past the body so a dead target
            // (CR 608.2b) skips it too.
            Opcode::JumpIfNot,
            Opcode::Jump,
            Opcode::Destroy,
            Opcode::Next,
            Opcode::BatchClose,
            Opcode::Ret,
            Opcode::Ret,
        ]
    );
}

#[test]
fn continuous_effect_union_shares_one_batch() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "White"}]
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
                                    "kind": "CreateContinuousEffect",
                                    "args": {
                                        "duration": "EndOfTurn",
                                        "evaluation": "Snapshot",
                                        "source": {"kind": "Source"},
                                        "affected": {
                                            "Objects": {
                                                "kind": "Union",
                                                "args": [
                                                    {"kind": "Targets", "args": 0},
                                                    {
                                                        "kind": "Zone",
                                                        "args": {
                                                            "scope": {"Shared": "Battlefield"},
                                                            "kind": "Permanent",
                                                            "filter": {
                                                                "kind": "AllOf",
                                                                "args": [
                                                                    {"kind": "CardType", "args": "Creature"},
                                                                    {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}}
                                                                ]
                                                            }
                                                        }
                                                    }
                                                ]
                                            }
                                        },
                                        "changes": [{
                                            "kind": "Pump",
                                            "args": {
                                                "power": {"kind": "Constant", "args": 1},
                                                "toughness": {"kind": "Constant", "args": 1}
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
    let card = lower::lower(&f).expect("continuous union lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("continuous union compiles");
    assert_single_batch(&row.ops);
    assert_eq!(row.effects.spell.len(), 2);
    assert_eq!(
        opcodes(&row.ops)
            .iter()
            .filter(|&&c| c == Opcode::AddEffect)
            .count(),
        2
    );
}

#[test]
fn tap_damage_and_counters_object_unions_share_one_batch() {
    let spell = |op_json: &str| {
        face_rec(&format!(
            r#"{{
                "characteristics": {{"card_types": ["Sorcery"], "supertypes": [], "subtypes": [], "mana_cost": [{{"Color": "Red"}}]}},
                "abilities": [{{
                    "kind": "Spell",
                    "args": {{
                        "announcement": {{"modes": null, "targets": [{{
                            "slot": 0, "count": {{"Exactly": {{"kind": "Constant", "args": 1}}}},
                            "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
                            "filter": {{"kind": "CardType", "args": "Creature"}},
                            "chooser": null, "constraints": [], "distribute": null, "players": null
                        }}]}},
                        "body": {{"instructions": [{{"kind": "Effect", "args": {{"operation": {op_json}}}}}]}}
                    }}
                }}]
            }}"#
        ))
    };
    let union_objs = r#"{"kind": "Union", "args": [
        {"kind": "Targets", "args": 0},
        {"kind": "Zone", "args": {"scope": {"Shared": "Battlefield"}, "kind": "Permanent", "filter": {"kind": "CardType", "args": "Creature"}}}
    ]}"#;
    let tap = spell(&format!(
        r#"{{"kind": "SetTapped", "args": {{"tapped": true, "objects": {union_objs}}}}}"#
    ));
    let dmg = spell(&format!(
        r#"{{"kind": "DealDamage", "args": {{"source": {{"kind": "Source"}}, "amount": {{"kind": "Constant", "args": 2}}, "preventable": true, "recipients": {{"kind": "Objects", "args": {union_objs}}}}}}}"#
    ));
    let ctr = spell(&format!(
        r#"{{"kind": "PutCounters", "args": {{"placements": [{{"selection": null, "kind": {{"PowerToughness": [1, 1]}}, "amount": {{"kind": "Constant", "args": 1}}, "recipients": {{"kind": "Objects", "args": {union_objs}}}}}]}}}}"#
    ));
    for (label, f, want) in [
        ("tap", tap, Opcode::Tap),
        ("damage", dmg, Opcode::DealDamage),
        ("counters", ctr, Opcode::AddCounters),
    ] {
        let card = lower::lower(&f).unwrap_or_else(|e| panic!("{label} lowers: {e}"));
        let row = layout::compile(&card, &Subtypes::default())
            .unwrap_or_else(|e| panic!("{label} compiles: {e}"));
        assert_single_batch(&row.ops);
        assert_eq!(
            opcodes(&row.ops).iter().filter(|&&c| c == want).count(),
            2,
            "{label}: {want:?}"
        );
    }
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
