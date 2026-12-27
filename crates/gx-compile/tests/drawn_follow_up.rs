//! Compiling "draw a card, then act on it" onto `DRAWN` (CR 121.6c, 614.11b,
//! 701.20a, 701.9a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    routine::compile(
        &Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
        &Subtypes::default(),
    )
}

fn draw_one(who: PlayerSet) -> Effect {
    Effect::Draw(who, Value::Fixed(1))
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// CR 121.6c, 614.11b: "draw a card and reveal it. If it isn't a land card,
/// discard it." compiles to `DRAW`, `DRAWN`, `REVEAL`, `TEST` (negated filter),
/// `DISCARD`.
#[test]
fn draw_reveal_if_not_land_discard_emits_drawn() {
    let got = compile(vec![
        draw_one(PlayerSet::One(PlayerRef::You)),
        Effect::Reveal(ObjSet::Moved(0)),
        Effect::If {
            cond: Cond::Not(Box::new(Cond::Compare(
                Value::Count(Box::new(ObjSet::MovedWhere(
                    0,
                    Box::new(Filter::Type(CardType::Land)),
                ))),
                Cmp::Ge,
                Value::Fixed(1),
            ))),
            then: vec![Effect::Discard(Box::new(Discard::Objects(ObjSet::Moved(
                0,
            ))))],
            otherwise: Vec::new(),
        },
    ])
    .expect("compiles");
    let want_head = assemble_text("DRAW ctx.controller, #1\nDRAWN r0\nREVEAL r0, #255\nRET")
        .expect("assembles");
    assert_eq!(
        format!("{:?}", &got.ops[..3]),
        format!("{:?}", &want_head[..3])
    );
    let k = codes(&got);
    let drawn = assemble_text("DRAWN r0").expect("assembles")[0].code();
    let reveal = assemble_text("REVEAL r0, #255").expect("assembles")[0].code();
    let test = assemble_text("TEST r0, #0, r0").expect("assembles")[0].code();
    let discard = assemble_text("DISCARD r0, #0, #0").expect("assembles")[0].code();
    assert!(k.contains(&drawn), "emits DRAWN: {k:?}");
    assert!(k.contains(&reveal), "emits REVEAL: {k:?}");
    assert!(k.contains(&test), "emits TEST: {k:?}");
    assert!(k.contains(&discard), "emits DISCARD: {k:?}");
}

/// An unread `Draw` emits no `DRAWN` op.
#[test]
fn an_unread_draw_emits_no_drawn() {
    let got = compile(vec![draw_one(PlayerSet::One(PlayerRef::You))]).expect("compiles");
    let drawn = assemble_text("DRAWN r0").expect("assembles")[0].code();
    assert!(!codes(&got).contains(&drawn), "no DRAWN for unread draw");
}

/// "Draw a card, then exile it." uses `DRAWN` and `EXILE`; with no card drawn nothing is exiled
/// (CR 609.3).
#[test]
fn draw_then_exile_emits_drawn() {
    let got = compile(vec![
        draw_one(PlayerSet::One(PlayerRef::You)),
        Effect::Move(ObjSet::Moved(0), Destination::Exile),
    ])
    .expect("compiles");
    let want =
        assemble_text("DRAW ctx.controller, #1\nDRAWN r0\nJUMP_IF_NOT r0, #4\nEXILE r0\nRET").expect("assembles");
    assert_eq!(format!("{:?}", got.ops), format!("{:?}", want));
}

/// A fixed multi-card draw read by a later reveal compiles to a loop of single
/// draws (`DRAW #1`, `DRAWN`, `SET_ADD`) so each draw is replaced individually
/// (CR 121.2, 614.11), then `REVEAL` over the collected set register.
#[test]
fn multi_card_draw_reveal_emits_single_draw_loop() {
    let got = compile(vec![
        Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(3)),
        Effect::Reveal(ObjSet::Moved(0)),
    ])
    .expect("multi-card draw compiles");
    let k = codes(&got);
    let draw = assemble_text("DRAW ctx.controller, #1").expect("assembles")[0].code();
    let drawn = assemble_text("DRAWN r0").expect("assembles")[0].code();
    let set_add = assemble_text("SET_ADD s0, r0, #0").expect("assembles")[0].code();
    let reveal = assemble_text("REVEAL r0, #255").expect("assembles")[0].code();
    assert!(k.contains(&draw), "emits DRAW: {k:?}");
    assert!(k.contains(&drawn), "emits DRAWN: {k:?}");
    assert!(k.contains(&set_add), "emits SET_ADD: {k:?}");
    assert!(k.contains(&reveal), "emits REVEAL: {k:?}");
}

/// Dynamic, multi-player, or unlinked drawn shapes refuse by name.
#[test]
fn unbuilt_drawn_shapes_refuse() {
    assert_eq!(
        compile(vec![
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::X),
            Effect::Reveal(ObjSet::Moved(0)),
        ])
        .expect_err("dynamic draw refused"),
        "compile:this way set"
    );
    assert_eq!(
        compile(vec![
            draw_one(PlayerSet::All),
            Effect::Reveal(ObjSet::Moved(0)),
        ])
        .expect_err("all-player draw refused"),
        "compile:this way set"
    );
    assert_eq!(
        compile(vec![Effect::Reveal(ObjSet::Moved(0))]).expect_err("reveal without draw refused"),
        "compile:reveal set"
    );
    assert_eq!(
        compile(vec![Effect::Discard(Box::new(Discard::Objects(
            ObjSet::Moved(0)
        )))])
        .expect_err("discard objects without draw refused"),
        "compile:discard objects set"
    );
}
