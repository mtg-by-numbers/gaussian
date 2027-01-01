//! A damage spell whose source is a target object compiles: the `DEAL_DAMAGE`
//! it emits takes the source target's register as its source operand, not
//! `ctx.self` (CR 120.2, 120.3).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::ObjRef;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};

fn face_rec(card_json: &str) -> FaceRec {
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
        card: json::parse(card_json.as_bytes()).expect("valid json"),
    }
}

/// A two-target sorcery: `source` deals damage equal to the power of target 0
/// to target 1 (CR 120.2, 120.3).
fn spell(source: &str) -> FaceRec {
    face_rec(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 4}}]
            }},
            "abilities": [{{
                "kind": "Spell",
                "args": {{
                    "announcement": {{
                        "modes": null,
                        "targets": [
                            {{
                                "slot": 0,
                                "count": {{"Exactly": {{"kind": "Constant", "args": 1}}}},
                                "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
                                "filter": {{"kind": "CardType", "args": "Creature"}},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            }},
                            {{
                                "slot": 1,
                                "count": {{"Exactly": {{"kind": "Constant", "args": 1}}}},
                                "kind": "DamageRecipient",
                                "filter": {{"kind": "Any"}},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            }}
                        ]
                    }},
                    "body": {{
                        "instructions": [{{
                            "kind": "Effect",
                            "args": {{
                                "operation": {{
                                    "kind": "DealDamage",
                                    "args": {{
                                        "source": {source},
                                        "recipients": {{"kind": "Objects", "args": {{"kind": "One", "args": {{"kind": "Target", "args": {{"slot": 1, "index": 0}}}}}}}},
                                        "amount": {{"kind": "ObjectProperty", "args": {{"property": "Power", "object": {{"kind": "Target", "args": {{"slot": 0, "index": 0}}}}, "information": "CurrentOrLastKnown"}}}},
                                        "preventable": true
                                    }}
                                }}
                            }}
                        }}]
                    }}
                }}
            }}]
        }}"#
    ))
}

#[test]
fn a_target_source_compiles_with_its_register_as_the_source() {
    let card = lower::lower(&spell(r#"{"kind":"Target","args":{"slot":0,"index":0}}"#))
        .expect("a target source lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell");
    };
    assert!(
        matches!(
            body.effects[0],
            Effect::DamageFrom {
                source: ObjRef::Target(0),
                to: Recipient::Objects(_),
                ..
            }
        ),
        "{:?}",
        body.effects[0]
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("a target source compiles");
    let damage: Vec<_> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .filter(|i| i.op == Opcode::DealDamage)
        .collect();
    assert_eq!(damage.len(), 1, "one DEAL_DAMAGE op: {:?}", row.ops);
    // The source is target 0's register, and the recipient target 1's.
    assert_eq!(damage[0].args[0], Arg::Reg(0), "{:?}", damage[0]);
    assert_eq!(damage[0].args[1], Arg::Reg(1), "{:?}", damage[0]);
    assert!(matches!(damage[0].args[2], Arg::Reg(_)), "{:?}", damage[0]);
}

#[test]
fn a_source_source_still_compiles_against_ctx_self() {
    let card = lower::lower(&spell(r#"{"kind":"Source"}"#)).expect("a source source lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("a source source compiles");
    let damage: Vec<_> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .filter(|i| i.op == Opcode::DealDamage)
        .collect();
    assert_eq!(damage.len(), 1);
    assert_eq!(damage[0].args[0], Arg::Ctx(Ctx::Source), "{:?}", damage[0]);
}

/// CR 120.1, 120.2: only an object can be a damage source; a target that may
/// name a player (`TargetKind::Player` or `TargetKind::Any`) must refuse
/// `compile:damage source`.
#[test]
fn damage_from_refuses_player_and_any_source_targets() {
    use gx_ir::card::Card;
    use gx_ir::effect::{Body, Players, Target, TargetKind};
    use gx_ir::filter::{CardType, Filter, ObjSet};
    use gx_ir::value::Value;

    for kind in [TargetKind::Player, TargetKind::Any] {
        let card = Card {
            types: vec![CardType::Sorcery],
            abilities: vec![Ability::Spell(Body {
                targets: vec![
                    Target {
                        kind,
                        filter: Filter::Any,
                        players: Players::All,
                    },
                    Target {
                        kind: TargetKind::Any,
                        filter: Filter::Any,
                        players: Players::All,
                    },
                ],
                effects: vec![Effect::DamageFrom {
                    source: ObjRef::Target(0),
                    to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
                    amount: Value::Fixed(3),
                }],
                ..Default::default()
            })],
            ..Card::default()
        };
        assert_eq!(
            layout::compile(&card, &Subtypes::default()).unwrap_err(),
            "compile:damage source",
            "expected refusal for source target kind {kind:?}"
        );
    }
}

/// Issue #1460 item 37 (CR 608.2h): when a body moves target 0 before
/// `DamageFrom { source: Target(0), .. }`, the compiler must snapshot target 0
/// in the pc-0 `LOAD` prologue and pass that copy register (not the followed
/// `r0`) as `DEAL_DAMAGE`'s source operand, both when another op reads target
/// 0's properties and when `DamageFrom` is the only reader.
#[test]
fn a_damage_from_source_reads_its_snapshot_after_it_moves() {
    use gx_compile::routine::compile;
    use gx_ir::arith::Expr;
    use gx_ir::effect::{Body, Players, Target, TargetKind};
    use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Zone};
    use gx_ir::value::Value;

    let targets = vec![
        Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        },
        Target {
            kind: TargetKind::Any,
            filter: Filter::Any,
            players: Players::All,
        },
    ];

    for amount in [
        Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        Value::Fixed(3),
    ] {
        let body = Body {
            targets: targets.clone(),
            effects: vec![
                Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
                Effect::DamageFrom {
                    source: ObjRef::Target(0),
                    to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
                    amount,
                },
            ],
            ..Default::default()
        };
        let compiled = compile(&body, &Subtypes::default()).expect("body compiles");
        let ops: Vec<_> = compiled
            .ops
            .iter()
            .filter_map(|o| Instr::decode(*o).ok())
            .collect();
        // pc 0 must be `LOAD r{k}, r0` with `k != 0`.
        assert_eq!(ops[0].op, Opcode::Load, "expected prologue LOAD: {ops:?}");
        assert_eq!(ops[0].args[1], Arg::Reg(0), "expected copy of r0: {ops:?}");
        let Arg::Reg(copy) = ops[0].args[0] else {
            panic!("expected register destination on LOAD: {:?}", ops[0]);
        };
        assert_ne!(copy, 0, "copy register must differ from r0: {ops:?}");
        let damage: Vec<_> = ops.iter().filter(|i| i.op == Opcode::DealDamage).collect();
        assert_eq!(damage.len(), 1, "one DEAL_DAMAGE op: {ops:?}");
        assert_eq!(
            damage[0].args[0],
            Arg::Reg(copy),
            "DEAL_DAMAGE source must be copy register r{copy}, not r0: {ops:?}"
        );
    }
}

/// Issue #1460 item 37 hot-path guard (CR 608.2h): when the body never moves
/// target 0, the prologue is still gated on `moved_mask`, so no `LOAD` copy
/// register is allocated and `DEAL_DAMAGE` keeps `r0`.
#[test]
fn a_damage_from_source_is_snapshotted_even_when_the_body_does_not_move_it() {
    use gx_compile::routine::compile;
    use gx_ir::arith::Expr;
    use gx_ir::effect::{Body, Players, Target, TargetKind};
    use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Zone};
    use gx_ir::value::Value;

    let body = Body {
        targets: vec![
            Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            },
            Target {
                kind: TargetKind::Any,
                filter: Filter::Any,
                players: Players::All,
            },
        ],
        effects: vec![Effect::DamageFrom {
            source: ObjRef::Target(0),
            to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
            amount: Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        }],
        ..Default::default()
    };
    let compiled = compile(&body, &Subtypes::default()).expect("body compiles");
    let ops: Vec<_> = compiled
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    assert!(
        !ops.iter().any(|i| i.op == Opcode::Load),
        "no prologue LOAD when target 0 is never moved: {ops:?}"
    );
    let damage: Vec<_> = ops.iter().filter(|i| i.op == Opcode::DealDamage).collect();
    assert_eq!(damage.len(), 1);
    assert_eq!(damage[0].args[0], Arg::Reg(0), "{ops:?}");
}

/// CR 120.2, 120.3, 608.2f: `ForEachObject` over a zone set with `DamageFrom`
/// using `ObjRef::Bound` for source, recipient, and power compiles to one
/// simultaneous batch (`BATCH_OPEN`..`FOR_EACH_IN`..`DEAL_DAMAGE`..`BATCH_CLOSE`).
#[test]
fn for_each_object_damage_from_self_compiles_in_one_batch() {
    use gx_compile::routine::compile;
    use gx_ir::arith::Expr;
    use gx_ir::each::ForEachObj;
    use gx_ir::effect::Body;
    use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Zone};
    use gx_ir::value::Value;

    let body = Body {
        effects: vec![Effect::ForEachObject(Box::new(ForEachObj {
            binding: 0,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Creature),
            },
            body: vec![Effect::DamageFrom {
                source: ObjRef::Bound(0),
                to: Recipient::Objects(ObjSet::One(ObjRef::Bound(0))),
                amount: Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Bound(0)))),
            }],
        }))],
        ..Default::default()
    };
    let compiled = compile(&body, &Subtypes::default()).expect("zone self-damage compiles");
    let ops: Vec<_> = compiled
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    assert!(ops.iter().any(|i| i.op == Opcode::BatchOpen), "{ops:?}");
    assert!(ops.iter().any(|i| i.op == Opcode::ForEachIn), "{ops:?}");
    let damage: Vec<_> = ops.iter().filter(|i| i.op == Opcode::DealDamage).collect();
    assert_eq!(damage.len(), 1, "{ops:?}");
    assert_eq!(damage[0].args[0], damage[0].args[1], "{:?}", damage[0]);
    assert!(ops.iter().any(|i| i.op == Opcode::BatchClose), "{ops:?}");
}

/// CR 120.1, 120.2: `DamageFrom` accepts `TargetKind::UpTo(TargetBase::Object(_), _)`
/// as a source target while still refusing player-capable `UpTo` targets.
#[test]
fn damage_from_accepts_up_to_object_source_and_refuses_player_capable_up_to() {
    use gx_compile::routine::compile;
    use gx_ir::effect::{Body, Players, Target, TargetBase, TargetKind};
    use gx_ir::filter::{CardType, Filter, ObjSet, Zone};
    use gx_ir::value::Value;

    let body = Body {
        targets: vec![
            Target {
                kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            },
            Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            },
        ],
        effects: vec![Effect::DamageFrom {
            source: ObjRef::Target(0),
            to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
            amount: Value::Fixed(2),
        }],
        ..Default::default()
    };
    assert!(compile(&body, &Subtypes::default()).is_ok());

    for base in [TargetBase::Player, TargetBase::Any] {
        let bad = Body {
            targets: vec![
                Target {
                    kind: TargetKind::UpTo(base, 0),
                    filter: Filter::Any,
                    players: Players::All,
                },
                Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                },
            ],
            effects: vec![Effect::DamageFrom {
                source: ObjRef::Target(0),
                to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
                amount: Value::Fixed(2),
            }],
            ..Default::default()
        };
        assert_eq!(
            compile(&bad, &Subtypes::default()).unwrap_err(),
            "compile:damage source"
        );
    }
}

/// CR 111.1, 120.2, 608.2c: `CreateTokensSized` followed by `ForEachObject(Created)`
/// emits `COLLECT_NEXT s0` and iterates `s0` to deal damage from the created token.
#[test]
fn for_each_object_over_created_sized_token_compiles() {
    use gx_compile::routine::compile;
    use gx_ir::each::ForEachObj;
    use gx_ir::effect::Body;
    use gx_ir::filter::{CardType, ObjSet, PlayerRef, PlayerSet};
    use gx_ir::tokens::{CreateTokens, TokenFace};
    use gx_ir::value::Value;

    let body = Body {
        effects: vec![
            Effect::CreateTokensSized(
                Box::new(CreateTokens {
                    count: Value::Fixed(1),
                    who: PlayerRef::You,
                    face: TokenFace {
                        types: vec![CardType::Creature],
                        subtypes: vec!["Horror".into()],
                        ..Default::default()
                    },
                }),
                (Value::Fixed(3), Value::Fixed(3)),
            ),
            Effect::ForEachObject(Box::new(ForEachObj {
                binding: 0,
                set: ObjSet::Created(0),
                body: vec![Effect::DamageFrom {
                    source: ObjRef::Bound(0),
                    to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
                    amount: Value::Fixed(3),
                }],
            })),
        ],
        ..Default::default()
    };
    let compiled = compile(&body, &Subtypes::default()).expect("created sized token damage compiles");
    let ops: Vec<_> = compiled
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    assert!(ops.iter().any(|i| i.op == Opcode::CollectNext), "{ops:?}");
    assert!(
        ops.iter().any(|i| i.op == Opcode::CreateTokenSized),
        "{ops:?}"
    );
    assert!(ops.iter().any(|i| i.op == Opcode::ForEachIn), "{ops:?}");
    assert!(ops.iter().any(|i| i.op == Opcode::DealDamage), "{ops:?}");
}

/// CR 603.10a, 608.2h: "attach all Equipment attached to that creature" means what it wore as it
/// left, which the program can't read, so the set refuses; Equipment of any host compiles.
#[test]
fn attaching_what_one_object_wears_refuses() {
    use gx_compile::routine::compile;
    use gx_ir::each::ForEachObj;
    use gx_ir::effect::Body;
    use gx_ir::filter::{CardType, Filter, ObjSet, Zone};

    let body = |filter| Body {
        effects: vec![Effect::ForEachObject(Box::new(ForEachObj {
            binding: 0,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
            body: vec![Effect::Attach {
                what: ObjRef::Bound(0),
                to: ObjRef::Source,
            }],
        }))],
        ..Default::default()
    };
    let artifact = Filter::Type(CardType::Artifact);
    compile(&body(artifact.clone()), &Subtypes::default()).expect("a set of any host compiles");
    for o in [ObjRef::EventSubject, ObjRef::Target(0), ObjRef::Source] {
        let worn = Filter::AllOf(vec![artifact.clone(), Filter::AttachedTo(o)]);
        assert_eq!(
            compile(&body(worn), &Subtypes::default()).unwrap_err(),
            "engine:attach what was attached to an object"
        );
    }
}
