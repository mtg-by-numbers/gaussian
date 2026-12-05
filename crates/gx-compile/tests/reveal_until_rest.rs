//! `Library::RevealUntilRest` compiles to the ops `routine::m1p_reveal`
//! documents (CR 701.20a, 701.57a, 601.2, 118.9): the same text the scenarios
//! `701/reveal-until-a-land-the-rest-to-the-graveyard` and
//! `701/discover-casts-or-keeps-the-found-card` run, and each refusal.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, Zone};
use gx_ir::library::{Dest, Library, Rest};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;

fn found() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Land),
        Filter::Zone(Zone::Library),
    ])
}

fn reveal(player: PlayerRef, to: Dest, rest: Rest, cast_free: Option<Value>) -> Library {
    Library::RevealUntilRest {
        player,
        filter: found(),
        to,
        rest,
        cast_free,
        into: 0,
    }
}

fn body(effects: Vec<Library>) -> Body {
    Body {
        targets: Vec::new(),
        effects: effects
            .into_iter()
            .map(|l| Effect::Library(Box::new(l)))
            .collect(),
    }
}

fn ops_of(b: &Body) -> String {
    let c = compile(b, &Subtypes::default()).expect("the body compiles");
    format!("{:?}", c.ops)
}

fn refusal(l: Library) -> String {
    compile(&body(vec![l]), &Subtypes::default()).expect_err("refuses")
}

fn want(text: &str) -> String {
    format!(
        "{:?}",
        assemble_text(&text.replace("; ", "\n")).expect("ops")
    )
}

const GRAVE: Dest = Dest::Zone(Destination::Graveyard);
const HAND: Dest = Dest::Zone(Destination::Hand);

/// CR 701.20a: each opponent reveals until a land, every revealed card (the
/// land too) to its owner's graveyard in one batch: the found card stays in
/// `s1`, and the library read is the loop's seat.
#[test]
fn each_opponent_reveals_until_a_land_all_to_the_graveyard() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::Opponents,
            body: vec![Effect::Library(Box::new(reveal(
                PlayerRef::Bound(0),
                GRAVE,
                Rest::Graveyard,
                None,
            )))],
        }))],
    };
    let text = "FOR_EACH_SEAT r0, #1, #13; SET_OP s1, s1, #0; LOAD r1, #256; \
        MUL r1, r1, #256; ADD r1, r1, #1; TAKE_TOP s0, r0, r1; \
        FOR_EACH_IN r2, s0, #11; REVEAL r2, #255; SET_ADD s1, r2, #0; \
        TEST r3, #0, r2; JUMP_IF_NOT r3, #4; MOVE_SET s1, #3, #0; NEXT #0; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 701.57a, 118.9, 601.2: the found card is exiled, may be cast without
/// paying its mana cost (mana value at most the limit), else goes to the hand;
/// the rest go to the bottom in a random order.
#[test]
fn discover_exiles_may_casts_free_else_hand_and_bottoms_the_rest() {
    let b = body(vec![reveal(
        PlayerRef::You,
        HAND,
        Rest::Bottom,
        Some(Value::Fixed(5)),
    )]);
    let text = "SET_OP s1, s1, #0; LOAD r0, #256; MUL r0, r0, #256; ADD r0, r0, #1; \
        TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #17; REVEAL r1, #255; \
        SET_ADD s1, r1, #0; TEST r2, #0, r1; JUMP_IF_NOT r2, #3; SET_ADD s1, r1, #1; \
        MOVE r1, #5, #0; SET_ADD s0, r1, #0; CHOOSE_MAY r3, ctx.controller; JUMP_IF_NOT r3, #16; \
        CAST s0, #1, #5; MOVE_SET s0, #1, #0; MOVE_SET s1, #1024, #0; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 701.20a: the found card to the hand and the rest to the graveyard
/// (a reveal that is not a discover): the found card leaves `s1` first.
#[test]
fn the_found_card_to_hand_and_the_rest_to_the_graveyard() {
    let b = body(vec![reveal(PlayerRef::You, HAND, Rest::Graveyard, None)]);
    let text = "SET_OP s1, s1, #0; LOAD r0, #256; MUL r0, r0, #256; ADD r0, r0, #1; \
        TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #12; REVEAL r1, #255; \
        SET_ADD s1, r1, #0; TEST r2, #0, r1; JUMP_IF_NOT r2, #3; SET_ADD s1, r1, #1; \
        MOVE r1, #1, #0; MOVE_SET s1, #3, #0; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 400.6, 701.20a: onto the battlefield for you, the rest at the bottom.
#[test]
fn the_found_card_onto_the_battlefield_for_you() {
    let b = body(vec![reveal(
        PlayerRef::You,
        Dest::Battlefield,
        Rest::Bottom,
        None,
    )]);
    let text = "SET_OP s1, s1, #0; LOAD r0, #256; MUL r0, r0, #256; ADD r0, r0, #1; \
        TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #12; REVEAL r1, #255; \
        SET_ADD s1, r1, #0; TEST r2, #0, r1; JUMP_IF_NOT r2, #3; SET_ADD s1, r1, #1; \
        PUT_ONTO_BATTLEFIELD r1, ctx.controller, #0; MOVE_SET s1, #1024, #0; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// The seam's other shapes refuse by name.
#[test]
fn what_the_lane_does_not_build_refuses() {
    let mut l = reveal(PlayerRef::You, HAND, Rest::Bottom, None);
    if let Library::RevealUntilRest { into, .. } = &mut l {
        *into = 1;
    }
    assert_eq!(refusal(l), "engine:reveal until into");
    assert_eq!(
        refusal(reveal(PlayerRef::You, HAND, Rest::Top, None)),
        "engine:reveal until rest top"
    );
    for v in [
        Value::Fixed(-1),
        Value::Fixed(70_000),
        Value::Count(Box::new(gx_ir::filter::ObjSet::One(
            gx_ir::filter::ObjRef::Source,
        ))),
    ] {
        assert_eq!(
            refusal(reveal(PlayerRef::You, HAND, Rest::Bottom, Some(v))),
            "engine:reveal until cast limit"
        );
    }
    assert_eq!(
        refusal(reveal(
            PlayerRef::You,
            GRAVE,
            Rest::Bottom,
            Some(Value::Fixed(3))
        )),
        "engine:reveal until cast destination"
    );
    assert_eq!(
        refusal(reveal(
            PlayerRef::Bound(0),
            Dest::Battlefield,
            Rest::Bottom,
            None
        )),
        "engine:reveal until another battlefield"
    );
    // A seat nobody bound has no register.
    assert_eq!(
        refusal(reveal(PlayerRef::Bound(0), HAND, Rest::Bottom, None)),
        "engine:players"
    );
    assert_eq!(
        refusal(reveal(
            PlayerRef::You,
            Dest::Zone(Destination::Exile),
            Rest::Bottom,
            None
        )),
        "engine:put zone"
    );
}

/// One library set per body: a second reveal, or a reveal beside a look.
#[test]
fn two_library_sets_in_one_body_refuse() {
    let b = body(vec![
        reveal(PlayerRef::You, HAND, Rest::Bottom, None),
        reveal(PlayerRef::You, HAND, Rest::Bottom, None),
    ]);
    assert_eq!(
        compile(&b, &Subtypes::default()).expect_err("refuses"),
        "engine:two library sets"
    );
}
