//! A payment of any amount of mana (CR 107.1b, 118.12) and the reflexive
//! trigger that reads how much was paid (CR 603.12): the ops, and the reads
//! that refuse by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_compile::routine::pay::{PAY_PHASE, PAY_SCALE};
use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

/// One red mana, paid any number of times.
fn any_red() -> Box<Pay> {
    let mut m = ManaCost::default();
    m.pips[3] = 1;
    Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::ManaAnyNumberOfTimes(m)],
        },
    })
}

/// "You may pay any amount of {R}. When you do, it deals that much damage."
fn body(pay: Effect, reads: Option<u8>) -> Body {
    let dmg = Effect::Damage {
        to: Recipient::Target(0),
        amount: Value::Expr(Box::new(Expr::Performed(reads.unwrap_or(0)))),
    };
    Body {
        targets: Vec::new(),
        effects: vec![Effect::May(vec![
            pay,
            Effect::Reflexive {
                after: 0,
                body: Box::new(Body {
                    targets: Vec::new(),
                    effects: if reads.is_some() {
                        vec![dmg]
                    } else {
                        Vec::new()
                    },
                    ..Default::default()
                }),
            },
        ])],
        ..Default::default()
    }
}

fn decoded(b: &Body) -> Result<Vec<Instr>, String> {
    let c = compile(b, &Subtypes::default())?;
    Ok(c.ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .collect())
}

/// CR 107.1b, 118.12: ask (the number pick), "at least one", pay, the amount
/// paid, the guard, and `REFLEX` carrying the amount's register (CR 603.12).
#[test]
fn a_payment_of_any_amount_asks_one_number_and_carries_it_to_the_trigger() {
    let ops = decoded(&body(Effect::PayMust(any_red()), None)).expect("compiles");
    let names: Vec<Opcode> = ops.iter().map(|i| i.op).collect();
    let ask = names
        .iter()
        .position(|&o| o == Opcode::PayCost)
        .expect("ask");
    assert_eq!(
        &names[ask..ask + 6],
        &[
            Opcode::PayCost,
            Opcode::Le,
            Opcode::PayCost,
            Opcode::Mul,
            Opcode::JumpIf,
            Opcode::Jump
        ],
        "{names:?}"
    );
    let imm = |i: &Instr| match i.args[1] {
        Arg::Imm(v) => v,
        a => panic!("{a:?}"),
    };
    let (a, p) = (imm(&ops[ask]), imm(&ops[ask + 2]));
    assert_eq!(a & PAY_SCALE, PAY_SCALE, "scaled by the pick");
    assert_eq!(a & 0x1000, 0x1000, "the ask poses the pick");
    assert_eq!(p & PAY_PHASE, PAY_PHASE, "then pays");
    let reflex = ops.iter().find(|i| i.op == Opcode::Reflex).expect("REFLEX");
    let Arg::Imm(r) = reflex.args[0] else {
        panic!("{reflex:?}")
    };
    assert_eq!(r & gx_prog::delayed::AMOUNT, gx_prog::delayed::AMOUNT);
}

/// A trigger that reads "that much" after a payment of any amount compiles;
/// after another payment it refuses, as it reads a value outside it.
#[test]
fn only_a_payment_of_any_amount_hands_its_amount_to_the_trigger() {
    let ok = body(Effect::Pay(any_red()), Some(u8::MAX));
    assert!(compile(&ok, &Subtypes::default()).is_ok());
    let plain = Pay {
        cost: Cost {
            parts: vec![CostPart::PayLife(Value::Fixed(2))],
        },
    };
    let bad = body(Effect::PayMust(Box::new(plain)), Some(u8::MAX));
    assert_eq!(
        compile(&bad, &Subtypes::default()).expect_err("refuses"),
        "compile:reflexive reads outer"
    );
}

/// Another cost part beside the amount refuses by name.
#[test]
fn any_amount_beside_another_part_refuses() {
    let mut p = any_red();
    p.cost.parts.push(CostPart::PayLife(Value::Fixed(1)));
    let b = body(Effect::PayMust(p), None);
    assert_eq!(
        compile(&b, &Subtypes::default()).expect_err("refuses"),
        "engine:pay any amount part"
    );
}
