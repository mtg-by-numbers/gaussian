//! A library search that follows another instruction, and its put (CR 701.23,
//! 608.2c): the compiler holds whether a search is live, so a put compiles
//! after any instruction ahead of its search and refuses with no search.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect};
use gx_ir::effect::Destination;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Supertype};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value;
use gx_prog::op::Opcode;

fn search() -> Effect {
    Effect::Library(Box::new(Library::Search {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        filter: Filter::AllOf(vec![
            Filter::Supertype(Supertype::Basic),
            Filter::Type(CardType::Land),
        ]),
        max: 1,
        exact: false,
        into: 0,
    }))
}

fn put() -> Effect {
    Effect::Library(Box::new(Library::Put {
        from: Chosen::Selected(0),
        to: Dest::Battlefield,
        tapped: true,
        controller: PlayerRef::You,
    }))
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        effects,
        ..Default::default()
    }
}

/// An instruction ahead of the search leaves the search and its put as they
/// compile alone.
#[test]
fn a_search_after_another_instruction_compiles() {
    let b = body(vec![gain(), search(), put()]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let at = |code: Opcode| {
        got.ops
            .iter()
            .position(|op| op.code() == code as u16)
            .expect("op present")
    };
    assert!(at(Opcode::Search) < at(Opcode::PutOntoBattlefield));
}

/// A put with no search ahead of it refuses.
#[test]
fn a_put_before_any_search_refuses() {
    let b = body(vec![gain(), put()]);
    assert_eq!(
        routine::compile(&b, &Subtypes::default()).unwrap_err(),
        "compile:selected without search"
    );
}

fn untap_found(of: u8) -> Effect {
    Effect::Untap(ObjSet::Moved(of))
}

fn put_to(to: Dest) -> Effect {
    Effect::Library(Box::new(Library::Put {
        from: Chosen::Selected(0),
        to,
        tapped: true,
        controller: PlayerRef::You,
    }))
}

/// The found card read after its put compiles: the put leaves the card, as
/// the object it became, in one register, and the untap acts on that register
/// (CR 400.7, 608.2c).
#[test]
fn a_found_card_read_after_its_put_compiles() {
    let b = body(vec![search(), put(), untap_found(1)]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let at = |code: Opcode| {
        got.ops
            .iter()
            .position(|op| op.code() == code as u16)
            .expect("op present")
    };
    assert!(at(Opcode::Search) < at(Opcode::PutOntoBattlefield));
    assert!(at(Opcode::PutOntoBattlefield) < at(Opcode::Test));
}

/// A found card put into a graveyard or hand is read there too.
#[test]
fn a_found_card_put_to_a_hand_or_graveyard_is_read() {
    for to in [Destination::Hand, Destination::Graveyard] {
        let b = body(vec![search(), put_to(Dest::Zone(to)), untap_found(1)]);
        routine::compile(&b, &Subtypes::default()).expect("compiles");
    }
}

/// Several cards a search put onto the battlefield are read as the set they entered as (CR 608.2c).
#[test]
fn a_found_read_of_several_cards_is_of_the_set_put() {
    let Effect::Library(l) = search() else {
        unreachable!()
    };
    let Library::Search { searcher, owner, filter, exact, into, .. } = *l else {
        unreachable!()
    };
    let many = Effect::Library(Box::new(Library::Search { searcher, owner, filter, max: 2, exact, into }));
    let b = body(vec![many, put(), untap_found(1)]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let at = |code: Opcode| got.ops.iter().position(|op| op.code() == code as u16);
    let (put, untap) = (at(Opcode::PutOntoBattlefield), at(Opcode::Untap));
    assert!(put.is_some() && put < untap, "{:?}", got.ops);
}
