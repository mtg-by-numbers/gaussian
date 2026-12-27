//! The counters on the source (`Expr::CountersOn(Some(k), Source)`, CR 608.2h,
//! 122.2) compile to `COUNT_COUNTERS` on `ctx.self`: live while the source is
//! there, and once it left (a sacrifice cost, a removal while its ability is on
//! the stack) the count its ability's last-known row keeps. A trigger row
//! compiles it only for an event that cannot be the source's own departure, as
//! that move forms the pending trigger before any row could hold the count.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::trigger_row;
use gx_compile::routine::compile;
use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

/// "You gain life equal to the number of `k` counters on this."
fn body(k: Counter) -> Body {
    Body {
        targets: vec![],
        effects: vec![Effect::GainLife(
            PlayerSet::One(gx_ir::filter::PlayerRef::You),
            Value::Expr(Box::new(Expr::CountersOn(Some(k), ObjRef::Source))),
        )],
        ..Default::default()
    }
}

fn step() -> TriggerEvent {
    TriggerEvent::Step {
        step: gx_ir::ability::Step::Upkeep,
        players: PlayerSet::One(gx_ir::filter::PlayerRef::You),
    }
}

/// An activated ability's body (CR 602.2) reads the source's count of any
/// kind with `COUNT_COUNTERS` on the source.
#[test]
fn an_ability_counts_the_source() {
    for k in [Counter::Charge, Counter::MinusOne, Counter::PlusOne] {
        let c = compile(&body(k), &Subtypes::default()).expect("compiles");
        let ops: Vec<Opcode> = c
            .ops
            .iter()
            .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
            .collect();
        assert!(ops.contains(&Opcode::CountCounters), "{k:?}: {ops:?}");
    }
}

/// Every event compiles, the source's own leaving too (CR 603.10a, 608.2h): the trigger it makes
/// keeps the counters the source had, and the routine reads them with `COUNT_COUNTERS`.
#[test]
fn a_trigger_row_counts_the_source_that_left() {
    let st = Subtypes::default();
    trigger_row(&step(), &body(Counter::Charge), &st).expect("an upkeep trigger");
    trigger_row(&step(), &body(Counter::PlusOne), &st).expect("an upkeep +1/+1 trigger");
    let dies = TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to: Zone::Graveyard,
        objects: Filter::SameObject(ObjRef::Source),
    };
    let leaves = TriggerEvent::Leaves(Filter::SameObject(ObjRef::Source));
    for ev in [dies, leaves] {
        let row = trigger_row(&ev, &body(Counter::Charge), &st).expect("its own leaving");
        let counts = |&op: &_| Instr::decode(op).is_ok_and(|i| i.op == Opcode::CountCounters);
        assert!(row.ops.iter().any(counts), "{ev:?}");
    }
}
