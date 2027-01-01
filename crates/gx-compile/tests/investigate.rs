//! Lowering and compilation for `Operation::Keyword` / `KeywordAction::Investigate`
//! (CR 701.16a): creating Clue artifact tokens with "{2}, Sacrifice this token: Draw a card."

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::op::{Arg, Instr, Opcode};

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
fn investigate_once_for_target_controller_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "White"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "chooser": null,
                            "constraints": [],
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "distribute": null,
                            "filter": {"kind": "CardType", "args": "Creature"},
                            "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                            "players": null,
                            "slot": 0
                        }]
                    },
                    "body": {"instructions": [
                        {"kind": "Effect", "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Destroy",
                                "args": {
                                    "objects": {"kind": "One", "args": {"kind": "Target", "args": {"index": 0, "slot": 0}}},
                                    "regeneration": true
                                }
                            }
                        }},
                        {"kind": "Effect", "args": {
                            "result": 4294967294,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Investigate": {"times": null}},
                                    "actor": {"kind": "One", "args": {"kind": "ControllerOf", "args": {"kind": "Target", "args": {"index": 0, "slot": 0}}}}
                                }
                            }
                        }}
                    ]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("investigate lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("investigate compiles");
    assert_eq!(row.tokens.spell.len(), 1);
    let clue = &row.tokens.spell[0];
    assert_eq!(clue.name, "Clue Token");
    assert_eq!(clue.row.colours, 0);
    assert_eq!(clue.row.abilities.len(), 1);
    assert_eq!(clue.row.abilities[0].cost[gx_prog::spell::GENERIC], 2);
}

#[test]
fn investigate_multiple_times_and_each_player_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "Blue"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Investigate": {"times": {"kind": "Constant", "args": 2}}},
                                    "actor": {"kind": "All"}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("multi-player investigate lowers");
    let row =
        layout::compile(&card, &Subtypes::default()).expect("multi-player investigate compiles");
    let ins: Vec<Instr> = row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok())
        .collect();
    let ops: Vec<Opcode> = ins.iter().map(|i| i.op).collect();
    let count = |op: Opcode| ops.iter().filter(|&&x| x == op).count();
    assert_eq!(
        count(Opcode::ForEachSeat),
        2,
        "one seat loop per investigate step"
    );
    assert_eq!(count(Opcode::CreateToken), 2);
    assert_eq!(count(Opcode::BatchOpen), 2);
    assert_eq!(count(Opcode::BatchClose), 2);
    // The batch wraps the loop, not the other way around: every BATCH_OPEN is
    // followed by its FOR_EACH_SEAT and its BATCH_CLOSE follows that loop's
    // NEXT (CR 101.4).
    for (i, op) in ops.iter().enumerate() {
        if *op != Opcode::BatchOpen {
            continue;
        }
        let head = i + 1;
        assert_eq!(
            ops[head],
            Opcode::ForEachSeat,
            "BATCH_OPEN must wrap the loop"
        );
        let Some(Arg::Imm(end)) = ins[head].args.get(2).copied() else {
            panic!("FOR_EACH_SEAT end is not an immediate");
        };
        let end = usize::from(end);
        assert_eq!(ops[end - 1], Opcode::Next, "the loop ends at NEXT");
        assert_eq!(ops[end], Opcode::BatchClose, "BATCH_CLOSE follows the loop");
    }
    let placeholders: Vec<Arg> = ins
        .iter()
        .filter(|i| i.op == Opcode::CreateToken)
        .map(|i| i.args[1])
        .collect();
    assert_eq!(placeholders, vec![Arg::Imm(0), Arg::Imm(1)]);
    assert_eq!(row.tokens.spell.len(), 2);
    assert!(row.tokens.spell.iter().all(|t| t.name == "Clue Token"));
}

#[test]
fn investigate_zero_times_emits_no_tokens() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Blue"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Investigate": {"times": {"kind": "Constant", "args": 0}}},
                                    "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("investigate 0 lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("investigate 0 compiles");
    let ops: Vec<Opcode> = row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect();
    assert!(!ops.contains(&Opcode::CreateToken));
    assert!(!ops.contains(&Opcode::BatchOpen));
    assert!(row.tokens.spell.is_empty());
}

#[test]
fn investigate_out_of_range_count_refuses() {
    for times_json in [
        r#"{"kind": "Constant", "args": -1}"#,
        r#"{"kind": "Constant", "args": 9}"#,
    ] {
        let raw = format!(
            r#"{{
                "characteristics": {{
                    "card_types": ["Sorcery"],
                    "supertypes": [],
                    "subtypes": [],
                    "mana_cost": [{{"Color": "Blue"}}],
                    "power_toughness": null
                }},
                "abilities": [{{
                    "kind": "Spell",
                    "args": {{
                        "announcement": {{"modes": null, "targets": []}},
                        "body": {{"instructions": [{{
                            "kind": "Effect",
                            "args": {{
                                "result": 4294967295,
                                "operation": {{
                                    "kind": "Keyword",
                                    "args": {{
                                        "action": {{"Investigate": {{"times": {times_json}}}}},
                                        "actor": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}
                                    }}
                                }}
                            }}
                        }}]}}
                    }}
                }}]
            }}"#
        );
        assert_eq!(
            lower::lower(&face_rec(&raw)).unwrap_err(),
            "engine:investigate count",
            "expected refusal for times = {times_json}"
        );
    }
}

#[test]
fn investigate_nested_in_optional_lowers_unbatched() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Blue"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {"instructions": [{
                        "kind": "Optional",
                        "args": {
                            "decider": {"kind": "AbilityController"},
                            "body": {"instructions": [{
                                "kind": "Effect",
                                "args": {
                                    "result": 4294967295,
                                    "operation": {
                                        "kind": "Keyword",
                                        "args": {
                                            "action": {"Investigate": {"times": {"kind": "Constant", "args": 2}}},
                                            "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                        }
                                    }
                                }
                            }]}
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("nested optional investigate lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("nested optional compiles");
    let ops: Vec<Opcode> = row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect();
    assert!(!ops.contains(&Opcode::BatchOpen));
    assert!(!ops.contains(&Opcode::BatchClose));
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::CreateToken).count(),
        2
    );
    assert_eq!(row.tokens.spell.len(), 2);
}

#[test]
fn proliferate_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Blue"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Proliferate": {"times": null}},
                                    "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("proliferate lowers (CR 701.34a)");
    let row = layout::compile(&card, &Subtypes::default()).expect("proliferate compiles");
    let ops: Vec<Opcode> = row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect();
    // CR 701.34a: one choice of any number of permanents and players.
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::ChooseObjs).count(),
        1,
        "one choice over the whole set: {ops:?}"
    );
    assert!(!ops.contains(&Opcode::ChooseMay), "ops {ops:?}");
    assert!(ops.contains(&Opcode::AddCounters), "ops {ops:?}");
}

/// Compiles `card_json` and returns its op codes.
fn compiled_ops(card_json: &str) -> Vec<Opcode> {
    let card = lower::lower(&face_rec(card_json)).expect("investigate lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("investigate compiles");
    row.ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect()
}

/// CR 701.16a: "each player investigates eight times" is eight Clue creations
/// in the seat loop; the loop's seat register and the creations' one shared
/// destination register fit the routine's registers.
#[test]
fn investigate_eight_times_each_player_compiles() {
    let ops = compiled_ops(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Blue"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Investigate": {"times": {"kind": "Constant", "args": 8}}},
                                    "actor": {"kind": "All"}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::CreateToken).count(),
        8
    );
    assert!(ops.contains(&Opcode::ForEachSeat));
}

/// CR 701.16a: a target (`r0`) plus "you investigate eight times" compiles:
/// the eight creations share one destination register.
#[test]
fn investigate_eight_times_with_a_target_compiles() {
    let ops = compiled_ops(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "White"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "chooser": null,
                            "constraints": [],
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "distribute": null,
                            "filter": {"kind": "CardType", "args": "Creature"},
                            "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                            "players": null,
                            "slot": 0
                        }]
                    },
                    "body": {"instructions": [
                        {"kind": "Effect", "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Destroy",
                                "args": {
                                    "objects": {"kind": "One", "args": {"kind": "Target", "args": {"index": 0, "slot": 0}}},
                                    "regeneration": true
                                }
                            }
                        }},
                        {"kind": "Effect", "args": {
                            "result": 4294967294,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Investigate": {"times": {"kind": "Constant", "args": 8}}},
                                    "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                }
                            }
                        }}
                    ]}
                }
            }]
        }"#,
    );
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::CreateToken).count(),
        8
    );
    assert!(ops.contains(&Opcode::Destroy));
}

/// A sorcery whose body is `effects`, compiled.
fn sorcery(effects: Vec<Effect>) -> Result<Vec<Instr>, String> {
    let body = Body {
        effects,
        ..Body::default()
    };
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(body)],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default())?;
    Ok(row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok())
        .collect())
}

fn draw() -> Effect {
    Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
}

/// CR 608.2: a body done again a number of times counts them down in a register read once, and goes
/// back to the first effect; one done again by choice only jumps.
#[test]
fn a_body_done_again_goes_back_to_its_first_effect() {
    let ops = |n| {
        let ins = sorcery(vec![draw(), Effect::Again(n)]).expect("compiles");
        ins.iter().map(|i| i.op).collect::<Vec<_>>()
    };
    let twice = ops(Some(Value::Fixed(2)));
    let at = |op| twice.iter().position(|&x| x == op).expect("the op");
    assert!(at(Opcode::Le) < at(Opcode::Draw), "0 times is no time: {twice:?}");
    assert!(at(Opcode::Draw) < at(Opcode::Sub), "{twice:?}");
    assert!(ops(None).contains(&Opcode::Jump));
}

/// A pass begins with none of the cards the pass before it moved: here a player may decline to mill, and
/// then nothing was milled this time (CR 608.2c).
#[test]
fn a_body_done_again_begins_with_empty_sets() {
    let mill = Effect::Mill(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    let milled = Cond::Compare(
        Value::Count(Box::new(ObjSet::MovedWhere(0, Box::new(Filter::Any)))),
        Cmp::Ge,
        Value::Fixed(1),
    );
    let again = Effect::If { cond: milled, then: vec![Effect::Again(None)], otherwise: vec![] };
    let ins = sorcery(vec![Effect::May(vec![mill]), again]).expect("compiles");
    let body = ins
        .iter()
        .position(|i| !matches!(i.op, Opcode::Load | Opcode::SetOp));
    let clears = ins.iter().rposition(|i| i.op == Opcode::SetOp);
    let last = clears.expect("a set is emptied");
    assert_eq!(Some(last + 1), body, "all before the pass: {ins:?}");
}

/// What stands after the end of a pass would never be done: refused, in an arm or beside it, and so is
/// a pass that ends inside an instruction done a number of times.
#[test]
fn a_body_done_again_from_its_middle_refuses() {
    let why = Err("engine:repeat process inside".to_string());
    assert_eq!(sorcery(vec![Effect::Again(None), draw()]).map(|_| ()), why);
    let may = Effect::May(vec![Effect::Again(None)]);
    assert_eq!(sorcery(vec![draw(), may, draw()]).map(|_| ()), why);
    let each = Effect::Repeat(Value::Fixed(2), vec![Effect::Again(None)]);
    let why = Err("engine:repeat body".to_string());
    assert_eq!(sorcery(vec![draw(), each]).map(|_| ()), why);
}
