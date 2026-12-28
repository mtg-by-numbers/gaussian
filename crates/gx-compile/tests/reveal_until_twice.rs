//! A `RevealUntil` clears set register `s1` at its head (CR 701.20a, 401.4):
//! the random `MOVE_SET` that bottoms the rest leaves the register's bits as
//! they were (`gx-core::exec::sets::random`), so a routine that re-enters the
//! same reveal-until (a seat loop) would otherwise carry the first run's cards
//! into the second and bottom them twice.
//!
//! One reveal-until per routine is the rule (`engine:two library sets`), so the
//! re-entry comes from a loop around it, which this file compiles.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, Zone};
use gx_ir::library::{Dest, Library};
use gx_ir::players::{ForEach, Seats};

fn until() -> Library {
    Library::RevealUntil {
        player: PlayerRef::You,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Zone(Zone::Library),
        ]),
        to: Dest::Battlefield,
        tapped: true,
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

/// CR 701.20a, 401.4: each run of the reveal-until starts from an empty `s1`.
#[test]
fn a_reveal_until_in_a_seat_loop_clears_the_set_before_its_loop() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::Library(Box::new(until()))],
        }))],
        ..Default::default()
    };
    let text = "FOR_EACH_SEAT r0, #0, #15; SET_OP s1, s1, #0; LOAD r1, #256; \
        MUL r1, r1, #256; ADD r1, r1, #1; TAKE_TOP s0, ctx.controller, r1; \
        FOR_EACH_IN r2, s0, #13; REVEAL r2, #255; SET_ADD s1, r2, #0; \
        TEST r3, #0, r2; JUMP_IF_NOT r3, #4; SET_ADD s1, r2, #1; \
        PUT_ONTO_BATTLEFIELD r2, ctx.controller, #1; MOVE_SET s1, #1024, #1024; \
        NEXT #0; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// One reveal-until, not in a loop: the clear comes before the load it guards.
#[test]
fn a_lone_reveal_until_clears_the_set_once() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(until()))],
        ..Default::default()
    };
    let text = "SET_OP s1, s1, #0; LOAD r0, #256; MUL r0, r0, #256; ADD r0, r0, #1; \
        TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #12; REVEAL r1, #255; \
        SET_ADD s1, r1, #0; TEST r2, #0, r1; JUMP_IF_NOT r2, #3; SET_ADD s1, r1, #1; \
        PUT_ONTO_BATTLEFIELD r1, ctx.controller, #1; MOVE_SET s1, #1024, #1024; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// Guard: a second reveal-until in the same routine still refuses, so the
/// seat loop is the reachable re-entry (`engine:two library sets`).
#[test]
fn a_second_reveal_until_in_one_routine_still_refuses() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Library(Box::new(until())),
            Effect::Library(Box::new(until())),
        ],
        ..Default::default()
    };
    assert_eq!(
        compile(&b, &Subtypes::default()).expect_err("refuses"),
        "engine:two library sets"
    );
}
