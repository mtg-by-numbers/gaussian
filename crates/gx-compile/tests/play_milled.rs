//! A play permission over the cards a mill put in a graveyard compiles to one
//! `PERMIT` per card still there (CR 305.1, 601.3, 701.17a): the mill keeps
//! its set register, and the permission loops over it. A permission over a
//! set no mill made refuses by name. Invented shapes only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect, GrantCount, GrantUntil, PlayGrant, PlayTerms};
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
/// card of it: the mill's `MOVE_SET` comes first, then the loop's `PERMIT`.
#[test]
fn a_permission_over_the_milled_cards_marks_each() {
    let b = body(vec![mill(), Effect::MayPlayThisTurn(ObjSet::Moved(0), false)]);
    let i = ops(&b);
    let at = |op| i.iter().position(|x| x.op == op);
    let (moved, play) = (at(Opcode::MoveSet), at(Opcode::Permit));
    assert!(moved.is_some() && play.is_some(), "{i:?}");
    assert!(moved < play, "the cards are milled before they are marked");
    assert!(at(Opcode::ForEachIn).is_some(), "one mark per milled card");
}

/// The permission's row says cast only, or not.
#[test]
fn a_cast_only_permission_is_cast_only() {
    for only in [true, false] {
        let b = body(vec![mill(), Effect::MayPlayThisTurn(ObjSet::Moved(0), only)]);
        let c = compile(&b, &Subtypes::default()).expect("compiles");
        assert_eq!(c.permits.iter().map(|p| p.cast_only).collect::<Vec<_>>(), [only]);
    }
}

/// With no mill before it the set names nothing: the compile refuses by name.
#[test]
fn a_permission_over_no_mill_refuses() {
    let b = body(vec![Effect::MayPlayThisTurn(ObjSet::Moved(0), false)]);
    let e = compile(&b, &Subtypes::default()).expect_err("no mill made the set");
    assert!(e.contains("this way set"), "{e}");
}

/// "You may cast one of them" marks each card with one row, in one batch, so that the marks are one
/// permission (CR 601.3); a land played from a graveyard would use up none, so "play" is refused.
#[test]
fn one_of_the_milled_cards_is_one_permission() {
    let one = |cast_only| {
        let play = PlayTerms {
            cast_only,
            count: GrantCount::One,
            ..PlayTerms::plain(PlayerRef::You, GrantUntil::EndOfTurn)
        };
        let cards = ObjSet::Moved(0);
        body(vec![mill(), Effect::PlayGrant(Box::new(PlayGrant { cards, play }))])
    };
    let c = compile(&one(true), &Subtypes::default()).expect("compiles");
    assert!(c.permits.iter().all(|p| p.one) && c.permits.len() == usize::from(gx_prog::side::ONE_ROWS));
    let i = ops(&one(true));
    let at = |op| i.iter().position(|x| x.op == op).expect("the op");
    let play = at(Opcode::Permit);
    assert_eq!(i.iter().filter(|x| x.op == Opcode::Permit).count(), 1);
    assert!((at(Opcode::BatchOpen)..at(Opcode::BatchClose)).contains(&play), "{i:?}");
    assert!(compile(&one(false), &Subtypes::default()).is_err());
}
