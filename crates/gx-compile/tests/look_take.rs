//! `Library::LookTake`, `RevealUntil` and `RevealFound` compile to the ops
//! `routine::library::look` documents (CR 701.20a, 701.20e, 401.4): the same
//! text the scenarios `401/look-take-one-rest-on-the-bottom-randomly` and
//! `701/reveal-until-a-land-puts-it-onto-the-battlefield` run, and the
//! refusals of one library set per body.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, Zone};
use gx_ir::library::{Dest, Library};
use gx_ir::value::Value;

fn body(effects: Vec<Library>) -> Body {
    Body {
        targets: Vec::new(),
        effects: effects
            .into_iter()
            .map(|l| Effect::Library(Box::new(l)))
            .collect(),
        ..Default::default()
    }
}

fn in_library(t: CardType) -> Filter {
    Filter::AllOf(vec![Filter::Type(t), Filter::Zone(Zone::Library)])
}

fn look(n: i32, upto: u8, to: Dest) -> Library {
    Library::LookTake {
        player: PlayerRef::You,
        n: Value::Fixed(n),
        pick: in_library(CardType::Artifact),
        upto,
        reveal: true,
        to,
        tapped: false,
    }
}

fn until() -> Library {
    Library::RevealUntil {
        player: PlayerRef::You,
        filter: in_library(CardType::Land),
        to: Dest::Battlefield,
        tapped: true,
    }
}

fn search() -> Library {
    Library::Search {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        filter: in_library(CardType::Land),
        max: 1,
        exact: false,
        into: 0,
    }
}

fn ops_of(b: &Body) -> String {
    let c = compile(b, &Subtypes::default()).expect("the body compiles");
    format!("{:?}", c.ops)
}

fn want(text: &str) -> String {
    format!(
        "{:?}",
        assemble_text(&text.replace("; ", "\n")).expect("ops")
    )
}

fn refusal(b: &Body) -> String {
    compile(b, &Subtypes::default()).expect_err("the body refuses")
}

#[test]
fn a_look_take_to_the_hand_compiles_to_the_scenario_ops() {
    let b = body(vec![look(6, 1, Dest::Zone(Destination::Hand))]);
    let text = "TAKE_TOP s1, ctx.controller, #6; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; LOAD r1, #32769; \
        SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; BATCH_OPEN; \
        FOR_EACH_IN r0, s0, #13; REVEAL r0, #255; NEXT #10; BATCH_CLOSE; \
        MOVE_SET s0, #1, #1024; MOVE_SET s1, #1024, #1024; RET";
    assert_eq!(ops_of(&b), want(text));
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    assert_eq!(c.regs >> 4, 2, "two set registers: the picks and the look");
    assert!(c.library);
}

/// A pick still in the library after the put, an Aura with nothing to enchant, is one of the
/// cards for the bottom (CR 303.4g, 608.2c).
#[test]
fn a_look_take_onto_the_battlefield_puts_each_pick_tapped() {
    let mut l = look(6, 1, Dest::Battlefield);
    if let Library::LookTake { reveal, tapped, .. } = &mut l {
        (*reveal, *tapped) = (false, true);
    }
    let text = "TAKE_TOP s1, ctx.controller, #6; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; LOAD r1, #32769; \
        SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; BATCH_OPEN; \
        FOR_EACH_IN r0, s0, #13; PUT_ONTO_BATTLEFIELD r0, ctx.controller, #1; NEXT #10; \
        BATCH_CLOSE; FOR_EACH_IN r0, s0, #19; TEST r2, #10, r0; JUMP_IF_NOT r2, #18; \
        SET_ADD s1, r0, #0; NEXT #14; MOVE_SET s1, #1024, #1024; RET";
    assert_eq!(ops_of(&body(vec![l])), want(text));
}

#[test]
fn a_look_that_takes_nothing_still_bottoms_the_cards() {
    let text = "TAKE_TOP s1, ctx.controller, #3; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; MOVE_SET s1, #1024, #1024; RET";
    let b = body(vec![look(3, 0, Dest::Zone(Destination::Hand))]);
    assert_eq!(ops_of(&b), want(text));
}

/// CR 107.1b: looking at no cards, or a negative number, does nothing.
#[test]
fn a_look_at_zero_or_fewer_cards_has_no_ops() {
    for n in [0, -2] {
        let b = body(vec![look(n, 1, Dest::Zone(Destination::Hand))]);
        assert_eq!(ops_of(&b), want("RET"), "n {n}");
    }
}

#[test]
fn a_reveal_until_compiles_to_the_scenario_ops() {
    let text = "SET_OP s1, s1, #0; LOAD r0, #256; MUL r0, r0, #256; ADD r0, r0, #1; \
        TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #12; REVEAL r1, #255; \
        SET_ADD s1, r1, #0; TEST r2, #0, r1; JUMP_IF_NOT r2, #3; SET_ADD s1, r1, #1; \
        PUT_ONTO_BATTLEFIELD r1, ctx.controller, #1; MOVE_SET s1, #1024, #1024; RET";
    assert_eq!(ops_of(&body(vec![until()])), want(text));
}

#[test]
fn a_search_then_reveal_found_reveals_the_finds() {
    let text = "LOAD r0, #1; SEARCH r0, #0, ctx.controller; BATCH_OPEN; \
        FOR_EACH_IN r0, s0, #6; REVEAL r0, #255; NEXT #3; BATCH_CLOSE; RET";
    let b = body(vec![search(), Library::RevealFound(0)]);
    assert_eq!(ops_of(&b), want(text));
}

#[test]
fn a_reveal_found_needs_a_search_before_it() {
    let b = body(vec![Library::RevealFound(0)]);
    assert_eq!(refusal(&b), "compile:reveal without search");
    let b = body(vec![search(), Library::RevealFound(1)]);
    assert_eq!(refusal(&b), "compile:reveal without search");
    let b = body(vec![until(), Library::RevealFound(0)]);
    assert_eq!(refusal(&b), "compile:reveal without search");
}

#[test]
fn one_library_set_per_body() {
    let hand = Dest::Zone(Destination::Hand);
    for b in [
        body(vec![look(6, 1, hand), search()]),
        body(vec![search(), look(6, 1, hand)]),
        body(vec![until(), look(6, 1, hand)]),
        body(vec![look(6, 1, hand), until()]),
    ] {
        assert_eq!(refusal(&b), "engine:two library sets");
    }
}

/// CR 701.22a, 608.2c: a scry is over before the next instruction, which reads nothing of it. One
/// after a set would write over what is still read.
#[test]
fn a_scry_leaves_no_library_set() {
    let scry = Library::Scry(PlayerRef::You, Value::Fixed(1));
    assert!(ops_of(&body(vec![scry.clone(), until()])).contains("opcode"));
    assert_eq!(refusal(&body(vec![until(), scry])), "engine:two library sets");
}

#[test]
fn a_look_after_a_look_cannot_put_the_selected_cards() {
    let put = Library::Put {
        from: gx_ir::library::Chosen::Selected(0),
        to: Dest::Zone(Destination::Graveyard),
        tapped: false,
        controller: PlayerRef::You,
    };
    let b = body(vec![look(6, 1, Dest::Zone(Destination::Hand)), put]);
    assert_eq!(refusal(&b), "compile:selected without search");
}

#[test]
fn a_look_refuses_what_the_engine_does_not_build() {
    let mut other = look(6, 1, Dest::Zone(Destination::Hand));
    if let Library::LookTake { player, .. } = &mut other {
        *player = PlayerRef::Target(0);
    }
    assert_eq!(refusal(&body(vec![other])), "engine:look another library");
    let mut x = look(6, 1, Dest::Zone(Destination::Hand));
    if let Library::LookTake { n, .. } = &mut x {
        *n = Value::X;
    }
    assert_eq!(refusal(&body(vec![x])), "engine:look amount");
    let many = look(256, 1, Dest::Zone(Destination::Hand));
    assert_eq!(refusal(&body(vec![many])), "engine:look amount");
    let top = look(6, 1, Dest::Zone(Destination::LibraryTop));
    assert_eq!(refusal(&body(vec![top])), "engine:put zone");
    // CR 603.2, 508.7a: the player the event names is not the one a moved attack is at.
    let attacking = look(8, 1, Dest::BattlefieldAttacking);
    assert_eq!(
        refusal(&body(vec![attacking])),
        "engine:put attacking the event's player"
    );
}
