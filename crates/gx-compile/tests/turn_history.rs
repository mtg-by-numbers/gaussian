//! "An opponent was dealt N or more damage this turn" compiles (M1P-5c; CR
//! 102.2, 120.3a, 500.4): `Cond::OpponentHistory` becomes a loop over the
//! controller's opponents reading each seat's damage tally (`GET_TALLY`) and
//! comparing it with the number, 1 when some opponent passes. A tally no
//! compile path reads yet refuses by the lane's name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::arith::History;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};

/// A body gaining 1 life when some opponent's tally `h` is at least 7.
fn body(h: History) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::OpponentHistory(h, Cmp::Ge, Value::Fixed(7)),
            then: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: Vec::new(),
        }],
    }
}

/// CR 120.3a, 102.2: the damage tally of each opponent is read.
#[test]
fn the_damage_history_reads_each_opponents_tally() {
    let c = compile(&body(History::DamageTaken), &Subtypes::default()).expect("compiles");
    // `GET_TALLY` (0x2D) of tally id 6, `DAMAGE_TAKEN`, inside the seat loop
    // `FOR_EACH_SEAT` (0x08) over the opponents (`#1`).
    let at = |code: u8, b: Option<u8>, c6: bool| {
        c.ops
            .iter()
            .any(|o| o.opcode == code && b.is_none_or(|b| o.b == b.into()) && (!c6 || o.c == 6))
    };
    assert!(at(0x2D, None, true), "{:?}", c.ops);
    assert!(at(0x08, Some(1), false), "{:?}", c.ops);
}

/// Every other tally keeps the lane's refusal until a lane reads it.
#[test]
fn every_other_tally_refuses_by_name() {
    for h in [
        History::LifeGained,
        History::LifeLost,
        History::Attacked,
        History::CreaturesDied,
        History::NonlandEntered,
    ] {
        let got = compile(&body(h), &Subtypes::default()).err();
        assert_eq!(
            got.as_deref(),
            Some("engine:m1p history not built"),
            "{h:?}"
        );
    }
}
