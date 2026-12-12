//! A resolving payment whose cost is a choice of two (`CostPart::OneOf`, CR
//! 118.8, 118.12): compiles to two `PAY_COST` pairs (`j = 0` and `j = 1`) over
//! one result register, jumping past the second when the first was paid. A
//! mandatory choice (`Effect::PayMust`, `Effect::PayBy { must: true }`) marks
//! the first ask with `PAY_OR` and the second with `PAY_MUST`, so the engine
//! asks only when both options can be paid and otherwise pays the sole
//! payable option without asking.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_compile::routine::pay::{PAY_MUST, PAY_OR, PAY_PAYER, PAY_PHASE, PAY_UNLESS};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::pay::{Pay, PayBy};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

fn one_of(a: CostPart, b: CostPart) -> Cost {
    Cost {
        parts: vec![CostPart::OneOf(vec![
            Cost { parts: vec![a] },
            Cost { parts: vec![b] },
        ])],
    }
}

fn sac_artifact() -> CostPart {
    CostPart::Sacrifice {
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Artifact)]),
        },
        count: 1,
    }
}

fn discard_one() -> CostPart {
    CostPart::Discard {
        count: 1,
        filter: Filter::Any,
        random: false,
    }
}

fn pay_ops(body: &Body) -> Vec<(u8, u16, u16)> {
    let c = routine::compile(body, &Subtypes::default()).expect("compiles");
    c.ops
        .iter()
        .filter_map(|&op| {
            let Instr {
                op: Opcode::PayCost,
                args: [Arg::Reg(r), Arg::Imm(ix), Arg::Imm(off)],
            } = Instr::decode(op).ok()?
            else {
                return None;
            };
            Some((r, ix, off))
        })
        .collect()
}

/// CR 118.8, 118.12: an optional `OneOf` emits two optional `PAY_COST` pairs
/// on the same result register (`j = 0`, `j = 1`) with distinct entry offsets.
#[test]
fn optional_one_of_emits_two_pay_pairs_on_one_register() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: one_of(sac_artifact(), discard_one()),
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    let ops = pay_ops(&body);
    assert_eq!(ops.len(), 4, "{ops:?}");
    let r = ops[0].0;
    assert!(ops.iter().all(|o| o.0 == r), "same register: {ops:?}");
    assert_eq!(ops[0].1, 0);
    assert_eq!(ops[1].1, PAY_PHASE);
    assert_eq!(ops[2].1, 1);
    assert_eq!(ops[3].1, PAY_PHASE | 1);
    assert_eq!(ops[0].2, ops[1].2);
    assert_eq!(ops[2].2, ops[3].2);
    assert_ne!(ops[0].2, ops[2].2);
}

/// CR 118.8, 118.12: a mandatory `OneOf` marks the first ask with `PAY_OR`
/// and the second ask with `PAY_MUST`, and carries `PAY_PAYER` for `PayBy`.
#[test]
fn mandatory_one_of_marks_pay_or_then_pay_must() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::PayBy(Box::new(PayBy {
            payer: PlayerRef::You,
            pay: Pay {
                cost: one_of(sac_artifact(), discard_one()),
            },
            must: true,
        }))],
        ..Default::default()
    };
    let ops = pay_ops(&body);
    assert_eq!(ops.len(), 4, "{ops:?}");
    assert_eq!(ops[0].1 & 0xff, PAY_OR | PAY_PAYER);
    assert_eq!(ops[1].1 & 0xff, PAY_PHASE | PAY_PAYER);
    assert_eq!(ops[2].1 & 0xff, PAY_MUST | PAY_PAYER | 1);
    assert_eq!(ops[3].1 & 0xff, PAY_PHASE | PAY_PAYER | 1);
}

/// CR 118.12a: `unless` (`Cond::Not(Paid(0))`) marks both asks of an optional
/// `OneOf` with `PAY_UNLESS`.
#[test]
fn unless_one_of_marks_both_asks() {
    let mana = |g| {
        CostPart::Mana(ManaCost {
            generic: g,
            ..ManaCost::default()
        })
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: one_of(mana(1), CostPart::PayLife(Value::Fixed(1))),
            })),
            Effect::If {
                cond: Cond::Not(Box::new(Cond::Paid(0))),
                then: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    let ops = pay_ops(&body);
    assert_eq!(ops.len(), 4, "{ops:?}");
    assert_eq!(ops[0].1, PAY_UNLESS);
    assert_eq!(ops[2].1, PAY_UNLESS | 1);
}

/// A `OneOf` with other than two options, beside another part, nested, or
/// after an earlier payment stays refused by name.
#[test]
fn unsupported_one_of_shapes_refuse() {
    let st = Subtypes::default();
    let three = Body {
        targets: Vec::new(),
        effects: vec![Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::OneOf(vec![
                    Cost {
                        parts: vec![sac_artifact()],
                    },
                    Cost {
                        parts: vec![discard_one()],
                    },
                    Cost {
                        parts: vec![CostPart::PayLife(gx_ir::value::Value::Fixed(1))],
                    },
                ])],
            },
        }))],
        ..Default::default()
    };
    assert_eq!(
        routine::compile(&three, &st).unwrap_err(),
        "engine:cost part one of arity"
    );

    let after_pay = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost {
                    parts: vec![CostPart::PayLife(gx_ir::value::Value::Fixed(1))],
                },
            })),
            Effect::Pay(Box::new(Pay {
                cost: one_of(sac_artifact(), discard_one()),
            })),
        ],
        ..Default::default()
    };
    assert_eq!(
        routine::compile(&after_pay, &st).unwrap_err(),
        "compile:pay count"
    );
}
