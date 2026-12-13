//! Compiling "reveal the top card of a library, then act on it" (CR 701.20a,
//! 701.20b, 608.2c, 608.2h): `Library::RevealTop` and the readers `ObjSet::Moved(i)`
//! and `ObjSet::MovedWhere(i, f)` of its card.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::value::{Cmp, Value};

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    let body = Body {
        effects,
        ..Default::default()
    };
    routine::compile(&body, &Subtypes::default())
}

fn reveal() -> Effect {
    Effect::Library(Box::new(Library::RevealTop {
        player: PlayerRef::You,
        n: 1,
    }))
}

fn move_it(d: Destination) -> Effect {
    Effect::Move(ObjSet::Moved(0), d)
}

/// "If it is a land card, put it into your hand, otherwise into the graveyard."
fn if_land() -> Effect {
    let lands = ObjSet::MovedWhere(0, Box::new(Filter::Type(CardType::Land)));
    Effect::If {
        cond: Cond::Compare(Value::Count(Box::new(lands)), Cmp::Ge, Value::Fixed(1)),
        then: vec![move_it(Destination::Hand)],
        otherwise: vec![move_it(Destination::Graveyard)],
    }
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

fn code(asm: &str) -> u16 {
    assemble_text(asm).expect("assembles")[0].code()
}

/// CR 701.20a, 701.20b: the top card is taken, shown to every seat and tested in
/// the library: a mill's test, with the graveyard, is one more filter word.
#[test]
fn a_reveal_takes_shows_and_tests_the_card() {
    let got = compile(vec![reveal(), if_land()]).expect("compiles");
    let want = assemble_text("TAKE_TOP s0, ctx.controller, #1\nRET").expect("assembles");
    assert_eq!(format!("{:?}", got.ops[0]), format!("{:?}", want[0]));
    assert!(codes(&got).contains(&code("REVEAL r0, #255")));
    let mill = Effect::Mill(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    let milled = compile(vec![mill, if_land()]).expect("compiles");
    assert!(milled.words.len() > got.words.len(), "{:?}", got.words);
}

/// CR 608.2h, 202.3: the number a later effect reads is taken from the card.
#[test]
fn a_mana_value_is_read_from_the_card() {
    let mv = Value::Expr(Box::new(Expr::Sum(Prop::ManaValue, ObjSet::Moved(0))));
    let lose = Effect::LoseLife(PlayerSet::One(PlayerRef::You), mv);
    let got = compile(vec![reveal(), move_it(Destination::Hand), lose]).expect("compiles");
    assert!(codes(&got).contains(&code("GET r0, r0, #2")));
}
