//! A play permission over the cards a mill put in a graveyard compiles to one
//! `MAY_PLAY` per card still there (CR 305.1, 601.3, 701.17a): the mill keeps
//! its set register, and the permission loops over it. A permission over a
//! set no mill made refuses by name. Invented shapes only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn mill() -> Effect {
    Effect::Mill(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
}

fn ops(b: &Body) -> Vec<Instr> {
    let c = compile(b, &Subtypes::default()).expect("compiles");
    c.ops.iter().filter_map(|&w| Instr::decode(w).ok()).collect()
}

/// "Mill a card, then play it this turn" keeps the mill's set and marks each
/// card of it: the mill's `MOVE_SET` comes first, then the loop's `MAY_PLAY`.
#[test]
fn a_permission_over_the_milled_cards_marks_each() {
    let b = body(vec![mill(), Effect::MayPlayThisTurn(ObjSet::Moved(0), false)]);
    let i = ops(&b);
    let at = |op| i.iter().position(|x| x.op == op);
    let (moved, play) = (at(Opcode::MoveSet), at(Opcode::MayPlay));
    assert!(moved.is_some() && play.is_some(), "{i:?}");
    assert!(moved < play, "the cards are milled before they are marked");
    assert!(at(Opcode::ForEachIn).is_some(), "one mark per milled card");
}

/// A cast-only permission is the same ops with the operand set.
#[test]
fn a_cast_only_permission_sets_the_operand() {
    let b = body(vec![mill(), Effect::MayPlayThisTurn(ObjSet::Moved(0), true)]);
    let play = ops(&b).into_iter().find(|x| x.op == Opcode::MayPlay).expect("MAY_PLAY");
    assert_ne!(play.args, ops(&body(vec![mill(), Effect::MayPlayThisTurn(ObjSet::Moved(0), false)]))
        .into_iter().find(|x| x.op == Opcode::MayPlay).expect("MAY_PLAY").args);
}

/// With no mill before it the set names nothing: the compile refuses by name.
#[test]
fn a_permission_over_no_mill_refuses() {
    let b = body(vec![Effect::MayPlayThisTurn(ObjSet::Moved(0), false)]);
    let e = compile(&b, &Subtypes::default()).expect_err("no mill made the set");
    assert!(e.contains("this way set"), "{e}");
}
