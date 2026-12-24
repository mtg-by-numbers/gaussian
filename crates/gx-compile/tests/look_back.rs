//! When a read of the cards an earlier instruction moved is compiled (CR 608.2i): right after
//! the move when an instruction between can move the cards on, else where it stands; an
//! instruction that acts on the cards always looks for them as it runs (CR 400.7j).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::arith::Expr;
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::modal::Modal;
use gx_ir::value::Value;

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn discard() -> Effect {
    Effect::Discard(Box::new(Discard::Cards {
        players: you(),
        count: Value::Fixed(2),
        random: false,
    }))
}

fn draw() -> Effect {
    Effect::Draw(you(), Value::Fixed(2))
}

fn lands() -> Box<ObjSet> {
    Box::new(ObjSet::MovedWhere(
        0,
        Box::new(Filter::Type(CardType::Land)),
    ))
}

fn lose(n: Value) -> Effect {
    Effect::LoseLife(you(), n)
}

/// The op codes of the routine of `effects`.
fn codes(effects: Vec<Effect>) -> Vec<u16> {
    let body = Body {
        effects,
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default()).expect("compiles");
    c.ops.iter().map(|o| o.code()).collect()
}

/// Where the first op written `text` stands in `ops`.
fn at(ops: &[u16], text: &str) -> usize {
    let code = assemble_text(text).expect("assembles")[0].code();
    ops.iter()
        .position(|c| *c == code)
        .unwrap_or_else(|| panic!("no {text} in {ops:?}"))
}

const LOOP: &str = "FOR_EACH_IN r0, s0, #1\nNEXT #0";
const DRAW: &str = "DRAW ctx.controller, #2";
const LOSE: &str = "LOSE_LIFE ctx.controller, #1";

/// Discard, draw, "for each land card discarded this way": counted before the draw.
#[test]
fn a_count_is_made_before_a_draw_can_move_the_cards() {
    let ops = codes(vec![discard(), draw(), lose(Value::Count(lands()))]);
    assert!(at(&ops, LOOP) < at(&ops, DRAW), "{ops:?}");
}

/// Nothing between that moves a card: the count stands at its read, one loop.
#[test]
fn a_count_with_no_move_between_stands_where_it_is_read() {
    let ops = codes(vec![
        discard(),
        lose(Value::Fixed(1)),
        lose(Value::Count(lands())),
    ]);
    assert!(at(&ops, LOSE) < at(&ops, LOOP), "{ops:?}");
}

/// The total mana value of milled cards, a draw between: folded before the draw.
#[test]
fn a_total_of_milled_cards_is_made_before_the_draw() {
    let sum = Value::Expr(Box::new(Expr::Sum(Prop::ManaValue, ObjSet::Moved(0))));
    let mill = Effect::Mill(you(), Value::Fixed(2));
    let ops = codes(vec![mill, draw(), lose(sum)]);
    assert!(at(&ops, LOOP) < at(&ops, DRAW), "{ops:?}");
}

/// The same discard, draw and count as one mode's own effects (CR 700.2a).
#[test]
fn a_mode_keeps_the_count_of_its_own_discard() {
    let mode = vec![discard(), draw(), lose(Value::Count(lands()))];
    let ops = codes(vec![Effect::Modal(Box::new(Modal {
        modes: vec![(0, vec![lose(Value::Fixed(1))]), (0, mode)],
    }))]);
    assert!(at(&ops, LOOP) < at(&ops, DRAW), "{ops:?}");
}

/// A later instruction of the same walk that acts on the cards finds them as it runs.
#[test]
fn a_move_of_the_cards_looks_for_them_as_it_runs() {
    let back = Effect::Move(*lands(), Destination::Hand);
    let ops = codes(vec![discard(), draw(), back]);
    assert!(at(&ops, DRAW) < at(&ops, LOOP), "{ops:?}");
}

/// A kept count read twice is compiled once, and no op between writes over it.
#[test]
fn a_kept_count_is_read_twice() {
    let twice = Value::Expr(Box::new(Expr::Mul(
        Value::Fixed(2),
        Value::Count(lands()),
    )));
    let ops = codes(vec![
        discard(),
        draw(),
        lose(twice),
        lose(Value::Count(lands())),
    ]);
    let test = assemble_text("TEST r0, #0, r0").expect("assembles")[0].code();
    assert_eq!(ops.iter().filter(|c| **c == test).count(), 1, "{ops:?}");
}
