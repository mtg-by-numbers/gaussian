//! Two library searches in one ability (CR 701.23a; #2769): `SEARCH` writes
//! its found cards to `s0`, so a second `Search` refuses `engine:two searches`
//! only while an earlier search's found set is still live (unconsumed). When
//! the searches sit in exclusive `If` arms or have a consuming `Put` between
//! them, both compile, and so does a scry after one.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, Supertype};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value;
use gx_prog::op::Opcode;

fn basic_land() -> Filter {
    Filter::AllOf(vec![
        Filter::Supertype(Supertype::Basic),
        Filter::Type(CardType::Land),
    ])
}

fn search(max: u8) -> Effect {
    Effect::Library(Box::new(Library::Search {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        filter: basic_land(),
        max,
        exact: false,
        into: 0,
    }))
}

fn put(to: Dest) -> Effect {
    Effect::Library(Box::new(Library::Put {
        from: Chosen::Selected(0),
        to,
        tapped: false,
        controller: PlayerRef::You,
    }))
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

#[test]
fn kicked_instead_arms_each_search_and_put_compile() {
    let b = body(vec![Effect::If {
        cond: Cond::Kicked,
        then: vec![search(2), put(Dest::Battlefield)],
        otherwise: vec![search(1), put(Dest::Battlefield)],
    }]);
    let compiled = routine::compile(&b, &Subtypes::default()).expect("kicked instead compiles");
    let searches: Vec<usize> = compiled
        .ops
        .iter()
        .enumerate()
        .filter_map(|(i, op)| (op.code() == Opcode::Search as u16).then_some(i))
        .collect();
    let puts: Vec<usize> = compiled
        .ops
        .iter()
        .enumerate()
        .filter_map(|(i, op)| (op.code() == Opcode::PutOntoBattlefield as u16).then_some(i))
        .collect();
    assert_eq!(searches.len(), 2);
    assert_eq!(puts.len(), 2);
    assert!(searches[0] < puts[0]);
    assert!(puts[0] < searches[1]);
    assert!(searches[1] < puts[1]);
}

#[test]
fn sequential_search_put_search_put_compiles() {
    let b = body(vec![
        search(1),
        put(Dest::Zone(Destination::Hand)),
        search(1),
        put(Dest::Battlefield),
    ]);
    let compiled = routine::compile(&b, &Subtypes::default()).expect("sequential searches compile");
    let search_count = compiled
        .ops
        .iter()
        .filter(|op| op.code() == Opcode::Search as u16)
        .count();
    let move_set_count = compiled
        .ops
        .iter()
        .filter(|op| op.code() == Opcode::MoveSet as u16)
        .count();
    let put_count = compiled
        .ops
        .iter()
        .filter(|op| op.code() == Opcode::PutOntoBattlefield as u16)
        .count();
    assert_eq!(search_count, 2);
    assert_eq!(move_set_count, 1);
    assert_eq!(put_count, 1);
}

#[test]
fn back_to_back_searches_still_refuse() {
    let b = body(vec![search(1), search(1), put(Dest::Battlefield)]);
    assert_eq!(
        routine::compile(&b, &Subtypes::default()).unwrap_err(),
        "engine:two searches"
    );
}

#[test]
fn unconsumed_arm_search_keeps_found_live_for_following_search() {
    let b = body(vec![
        Effect::If {
            cond: Cond::Kicked,
            then: vec![search(1)],
            otherwise: vec![],
        },
        search(1),
        put(Dest::Battlefield),
    ]);
    assert_eq!(
        routine::compile(&b, &Subtypes::default()).unwrap_err(),
        "engine:two searches"
    );
}

#[test]
fn may_search_put_then_search_put_compiles_but_unconsumed_may_refuses() {
    let ok = body(vec![
        Effect::May(vec![search(1), put(Dest::Zone(Destination::Hand))]),
        search(1),
        put(Dest::Battlefield),
    ]);
    let compiled = routine::compile(&ok, &Subtypes::default()).expect("may search+put compiles");
    assert_eq!(
        compiled
            .ops
            .iter()
            .filter(|op| op.code() == Opcode::Search as u16)
            .count(),
        2
    );

    let bad = body(vec![
        Effect::May(vec![search(1)]),
        search(1),
        put(Dest::Battlefield),
    ]);
    assert_eq!(
        routine::compile(&bad, &Subtypes::default()).unwrap_err(),
        "engine:two searches"
    );
}

#[test]
fn scry_after_search_waits_for_the_put() {
    let scry = || Effect::Library(Box::new(Library::Scry(PlayerRef::You, Value::Fixed(1))));
    let live = body(vec![search(1), scry()]);
    assert_eq!(
        routine::compile(&live, &Subtypes::default()).unwrap_err(),
        "engine:scry after search"
    );
    let away = body(vec![search(1), put(Dest::Battlefield), scry()]);
    assert!(routine::compile(&away, &Subtypes::default()).is_ok());
    // The scry's answer took the place of the found cards: a later put finds none.
    let late = body(vec![
        search(1),
        put(Dest::Battlefield),
        scry(),
        put(Dest::Battlefield),
    ]);
    assert_eq!(
        routine::compile(&late, &Subtypes::default()).unwrap_err(),
        "compile:selected without search"
    );
}
