//! A reflexive trigger after a move, a discard, a mill, a draw, a token or a
//! sacrifice of this (CR 603.12, 608.2c): the instruction writes the register
//! the trigger's guard reads, and the kinds that do not refuse by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

/// `step`, then a reflexive trigger with an empty body, inside a `May`.
fn after(step: Effect) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::May(vec![
            step,
            Effect::Reflexive {
                after: 0,
                body: Box::new(Body::default()),
            },
        ])],
    }
}

/// The opcodes `body` compiles to.
fn ops(body: &Body) -> Result<Vec<Opcode>, String> {
    let c = compile(body, &Subtypes::default())?;
    Ok(c.ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok().map(|i| i.op))
        .collect())
}

/// Whether `want` occurs in `ops` in this order, not necessarily adjacent.
fn in_order(ops: &[Opcode], want: &[Opcode]) -> bool {
    let mut it = ops.iter();
    want.iter().all(|w| it.any(|o| o == w))
}

/// The guard every kind ends in: a jump on the register, then `REFLEX`.
const GUARDED: [Opcode; 3] = [Opcode::JumpIf, Opcode::Jump, Opcode::Reflex];

#[test]
fn a_move_is_counted_before_the_guard() {
    // CR 603.12, 608.2c: the reflexive trigger follows only a move that was done.
    let body = after(Effect::Move(
        ObjSet::One(ObjRef::Source),
        Destination::Exile,
    ));
    let ops = ops(&body).expect("a move before a reflexive trigger compiles");
    let want = [Opcode::MoveSet, Opcode::CountSet];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_discard_is_measured_before_the_guard() {
    // CR 701.9a, 603.12: the cards that left every hand say it was done.
    let body = after(Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::One(PlayerRef::You),
        count: Value::Fixed(1),
        random: false,
    })));
    let ops = ops(&body).expect("a discard before a reflexive trigger compiles");
    let want = [Opcode::Count, Opcode::Discard, Opcode::Count, Opcode::Sub];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn sacrificing_this_is_counted_before_the_guard() {
    // CR 701.21a, 603.12: the source in the graveyard says it was sacrificed.
    let body = after(Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::One(ObjRef::Source),
        one: false,
    });
    let ops = ops(&body).expect("a sacrifice of this before a reflexive trigger compiles");
    let want = [Opcode::MoveSet, Opcode::CountSet];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_mill_is_counted_before_the_guard() {
    // CR 701.17a, 603.12: the cards that reached the graveyard say it was done.
    let body = after(Effect::Mill(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(2),
    ));
    let ops = ops(&body).expect("a mill before a reflexive trigger compiles");
    let want = [Opcode::TakeTop, Opcode::MoveSet, Opcode::CountSet];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_draw_is_measured_before_the_guard() {
    // CR 121.1, 603.12: the cards that reached the hand say it was done.
    let body = after(Effect::Draw(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(1),
    ));
    let ops = ops(&body).expect("a draw before a reflexive trigger compiles");
    let want = [Opcode::Count, Opcode::Draw, Opcode::Count, Opcode::Sub];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_token_is_counted_before_the_guard() {
    // CR 111.1, 608.2c, 603.12: the tokens that were made say it was done.
    let body = after(Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(1),
        who: PlayerRef::You,
        face: TokenFace::default(),
    })));
    let ops = ops(&body).expect("a token before a reflexive trigger compiles");
    let want = [Opcode::CollectNext, Opcode::CreateToken, Opcode::CountSet];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn other_shapes_refuse_by_name() {
    // A mill of every player has no one set to count.
    let all = after(Effect::Mill(PlayerSet::All, Value::Fixed(2)));
    assert_eq!(ops(&all).unwrap_err(), "engine:reflexive after Mill");
    // A random discard, another player's discard, a move that shuffles in.
    let random = after(Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::One(PlayerRef::You),
        count: Value::Fixed(1),
        random: true,
    })));
    assert_eq!(ops(&random).unwrap_err(), "engine:reflexive after Discard");
    let other = after(Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::All,
        count: Value::Fixed(1),
        random: false,
    })));
    assert_eq!(ops(&other).unwrap_err(), "engine:reflexive after Discard");
    // A draw by every player has no one hand to read.
    let every = after(Effect::Draw(PlayerSet::All, Value::Fixed(1)));
    assert_eq!(ops(&every).unwrap_err(), "engine:reflexive after Draw");
    let shuffled = after(Effect::Move(
        ObjSet::One(ObjRef::Source),
        Destination::LibraryShuffled,
    ));
    assert_eq!(ops(&shuffled).unwrap_err(), "engine:reflexive after Move");
}
