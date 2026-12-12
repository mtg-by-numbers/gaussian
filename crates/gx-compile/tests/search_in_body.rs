//! A library search that follows another instruction, and its put (CR 701.23,
//! 608.2c): the compiler holds whether a search is live, so a put compiles
//! after any instruction ahead of its search and refuses with no search.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Supertype};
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
