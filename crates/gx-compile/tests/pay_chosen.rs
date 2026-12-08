//! A payment of one card from among the cards the controller's mill took
//! (CR 118.12, 608.2c, 701.17a): compiled as one pick list of the milled
//! cards (or none), whose result `Cond::Paid` reads. On main it refused
//! `engine:cost move set`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    routine::compile(
        &Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
        &Subtypes::default(),
    )
}

fn mill(who: PlayerRef) -> Effect {
    Effect::Mill(PlayerSet::One(who), Value::Fixed(3))
}

fn pay(set: ObjSet, count: u8, to: Destination) -> Effect {
    Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::Move { set, count, to }],
        },
    }))
}

fn milled(k: u8) -> ObjSet {
    ObjSet::MovedWhere(k, Box::new(Filter::Type(CardType::Land)))
}

/// "If you don't, put a +1/+1 counter on this": effect 1 is the payment.
fn otherwise() -> Effect {
    Effect::If {
        cond: Cond::Not(Box::new(Cond::Paid(1))),
        then: vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Source),
            counter: Counter::PlusOne,
            count: Value::Fixed(1),
        }],
        otherwise: vec![],
    }
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// CR 118.12, 608.2c: the payment is a pick among the milled cards, up to one,
/// and what it paid is counted for the condition; no `PAY_COST` is asked.
#[test]
fn a_payment_from_the_milled_cards_is_a_pick() {
    let got = compile(vec![
        mill(PlayerRef::You),
        pay(milled(0), 1, Destination::Hand),
        otherwise(),
    ])
    .expect("compiles");
    let k = codes(&got);
    for op in [
        "CHOOSE_HAND r0, #0, r0",
        "MOVE_SET s0, #1, #0",
        "COUNT_SET r0, s0, #0",
    ] {
        let code = assemble_text(op).expect("assembles")[0].code();
        assert!(k.contains(&code), "{op} in {k:?}");
    }
    let ask = assemble_text("PAY_COST r0, #0, #0").expect("assembles")[0].code();
    assert!(!k.contains(&ask), "no yes-or-no is asked: {k:?}");
}

/// Another player's mill, several cards, another destination and a payment
/// that reads no mill keep their refusals.
#[test]
fn the_other_shapes_still_refuse() {
    for e in [
        compile(vec![
            mill(PlayerRef::Target(0)),
            pay(milled(0), 1, Destination::Hand),
        ]),
        compile(vec![
            mill(PlayerRef::You),
            pay(milled(0), 2, Destination::Hand),
        ]),
        compile(vec![
            mill(PlayerRef::You),
            pay(milled(0), 1, Destination::Exile),
        ]),
    ] {
        assert!(e.is_err(), "refuses");
    }
}

/// CR 118.12, 608.2d, 701.9a: "you may discard a card. If you do, ...": one
/// pick list of the hand and a decline, then the discard; no `PAY_COST` ask.
#[test]
fn an_optional_discard_is_one_pick_list() {
    let got = compile(vec![
        Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::Discard {
                    count: 1,
                    filter: Filter::Any,
                    random: false,
                }],
            },
        })),
        Effect::If {
            cond: Cond::Paid(0),
            then: vec![Effect::Draw(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: vec![],
        },
    ])
    .expect("compiles");
    let k = codes(&got);
    for op in [
        "CHOOSE_HAND r0, #0, r0",
        "MOVE_SET s0, #3, #4",
        "COUNT_SET r0, s0, #0",
    ] {
        let code = assemble_text(op).expect("assembles")[0].code();
        assert!(k.contains(&code), "{op} in {k:?}");
    }
    let ask = assemble_text("PAY_COST r0, #0, #0").expect("assembles")[0].code();
    assert!(!k.contains(&ask), "no yes-or-no is asked: {k:?}");
}
