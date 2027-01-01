//! Compiling "reveal the top card of a library, then act on it" (CR 701.20a,
//! 701.20b, 608.2c, 608.2h): `Library::RevealTops` and the readers `ObjSet::Moved(i)`
//! and `ObjSet::MovedWhere(i, f)` of its card.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::play::PlayCards;
use gx_ir::value::{Cmp, Value};

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    let body = Body {
        effects,
        ..Default::default()
    };
    routine::compile(&body, &Subtypes::default())
}

fn reveal() -> Effect {
    Effect::Library(Box::new(Library::RevealTops {
        players: PlayerSet::One(PlayerRef::You),
        n: Value::Fixed(1),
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

fn cast(set: ObjSet) -> Effect {
    Effect::PlayCards(Box::new(PlayCards {
        copies: None,
        by: gx_ir::filter::PlayerRef::You,
        set,
        free: true,
        instead: None,
        count: 1,
        into_exile: None,
        plays: false,
        any_mana_type: false,
        spell_filter: None,
    }))
}

/// "If it is still on top, draw a card."
fn draw_if_on_top() -> Effect {
    let top = ObjSet::MovedWhere(0, Box::new(Filter::Zone(gx_ir::filter::Zone::Library)));
    Effect::If {
        cond: Cond::Compare(Value::Count(Box::new(top)), Cmp::Ge, Value::Fixed(1)),
        then: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        otherwise: vec![],
    }
}

/// CR 118.9, 202.3, 608.2g: a cast within a cap is offered only when a face fits it
/// (`CAST_FREE | CAST_MAY`), of a copy of the reveal's set, which stays for the later test.
#[test]
fn a_capped_cast_is_of_a_copy_of_the_set() {
    let cap = Value::Expr(Box::new(Expr::Distinct(
        ObjSet::Zone {
            zone: gx_ir::filter::Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Land),
        },
        gx_ir::arith::DistinctProp::Names,
    )));
    let capped = ObjSet::MovedWhere(0, Box::new(Filter::Compare(Prop::ManaValue, Cmp::Le, cap)));
    let got = compile(vec![reveal(), cast(capped), draw_if_on_top()]).expect("compiles");
    let c = codes(&got);
    assert!(c.contains(&code("SET_OP s1, s0, #1")), "{c:?}");
    assert!(c.contains(&code("CAST s1, #3, r1")), "{c:?}");
    let plain = compile(vec![reveal(), cast(ObjSet::Moved(0))]).expect("compiles");
    assert!(
        codes(&plain).contains(&code("CAST s1, #65, #65535")),
        "{:?}",
        codes(&plain)
    );
}

/// A cap that is no mana value test refuses.
#[test]
fn another_cap_refuses() {
    let bad = ObjSet::MovedWhere(0, Box::new(Filter::Type(CardType::Land)));
    assert!(compile(vec![reveal(), cast(bad)]).is_err());
}

/// CR 701.20a: every `REVEAL` line shows the card to every seat (0xff); the scoped
/// wrong compile `reveal-to-first-seat` shows it to the first seat only (0x01).
#[test]
fn a_reveal_line_carries_every_seat_unless_the_toggle_is_on() {
    let ops = |c: &routine::Compiled| c.ops.iter().map(|o| format!("{o:?}")).collect::<Vec<_>>();
    let of = |asm: &str| format!("{:?}", assemble_text(asm).expect("assembles")[0]);
    let (all, first) = (of("REVEAL r0, #255"), of("REVEAL r0, #1"));
    let off = ops(&compile(vec![reveal(), if_land()]).expect("compiles"));
    assert!(off.contains(&all) && !off.contains(&first), "{off:?}");
    gx_compile::toggle::with(Some("reveal-to-first-seat"), || {
        let on = ops(&compile(vec![reveal(), if_land()]).expect("compiles"));
        assert!(on.contains(&first) && !on.contains(&all), "{on:?}");
    });
}
