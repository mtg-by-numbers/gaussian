//! `Library::RevealUntilRest` compiles to the ops `routine::m1p_reveal`
//! documents (CR 701.20a, 701.57a, 601.2, 118.9): the same text the scenarios
//! `701/reveal-until-a-land-the-rest-to-the-graveyard` and
//! `701/discover-casts-or-keeps-the-found-card` run, the rest kept in exile, a
//! read of the found card, and each refusal.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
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
        ..Default::default()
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
const BOTTOM: Dest = Dest::Zone(Destination::LibraryBottom);

/// CR 101.4, 701.20a: each opponent reveals until a land, then all opponents'
/// revealed cards (the land too) move to their owners' graveyards in one
/// `MOVE_SET` batch (or one per seat when total exceeds 80).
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
        ..Default::default()
    };
    let text = "SET_OP s0, s0, #0; FOR_EACH_SEAT r0, #1, #12; LOAD r1, #256; \
        MUL r1, r1, #256; ADD r1, r1, #1; TAKE_TOP s1, r0, r1; \
        FOR_EACH_IN r2, s1, #11; REVEAL r2, #255; TEST r3, #0, r2; \
        SET_ADD s0, r2, #0; JUMP_IF_NOT r3, #4; NEXT #1; \
        COUNT_SET r0, s0, #0; LE r0, r0, #80; JUMP_IF_NOT r0, #17; \
        MOVE_SET s0, #4099, #0; JUMP #27; FOR_EACH_SEAT r1, #1, #27; \
        SET_OP s1, s1, #0; FOR_EACH_IN r2, s0, #25; GET r3, r2, #5; \
        EQ r3, r3, r1; JUMP_IF_NOT r3, #24; SET_ADD s1, r2, #0; NEXT #19; \
        MOVE_SET s1, #4099, #0; NEXT #17; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// The ops of a discover of 5 up to the found card's hand move: every card
/// exiled as it is taken from the top (CR 701.57a), the found one's mana
/// value kept in `r2` (608.2h), the gated optional cast or the hand.
const DISCOVER: &str = "SET_OP s1, s1, #0; LOAD r2, #0; LOAD r0, #256; MUL r0, r0, #256; \
    ADD r0, r0, #1; TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #16; \
    TEST r2, #0, r1; MOVE r1, #5, #0; SET_ADD s1, r1, #0; JUMP_IF_NOT r2, #5; \
    SET_ADD s1, r1, #1; GET r2, r1, #3; SET_ADD s0, r1, #0; CAST s0, #3, #5; \
    MOVE r1, #1, #0";

/// CR 701.57a, 118.9, 601.2: every card taken is exiled; the found card may be
/// cast without paying its mana cost (mana value at most the limit), else goes
/// to the hand; the rest go from exile to the bottom in a random order. The act and its number are recorded last.
#[test]
fn discover_exiles_every_card_casts_free_else_hand_and_bottoms_the_rest() {
    let b = body(vec![reveal(
        PlayerRef::You,
        HAND,
        Rest::Bottom,
        Some(Value::Fixed(5)),
    )]);
    let text = format!(
        "{DISCOVER}; MOVE_SET s1, #1024, #1024; LOAD r3, #5; MUL r3, r3, #256; ADD r3, r3, #24; \
         DESIGNATE ctx.controller, #35, r3; RET"
    );
    assert_eq!(ops_of(&b), want(&text));
}

/// CR 702.85a, 608.2h: cascade's cap is one less than the spell's own mana
/// value, computed once before the loop and named by `CAST`; the found card
/// stays in `s1`, so a card not cast goes to the bottom with the rest.
#[test]
fn cascade_casts_under_a_computed_cap_else_bottoms_the_found_card_too() {
    let spell = || {
        Value::Expr(Box::new(Expr::Of(
            Prop::ManaValue,
            gx_ir::filter::ObjRef::Source,
        )))
    };
    let cap = Value::Expr(Box::new(Expr::Sub(spell(), Value::Fixed(1))));
    let b = body(vec![reveal(
        PlayerRef::You,
        BOTTOM,
        Rest::Bottom,
        Some(cap),
    )]);
    let text = "GET r0, ctx.self, #3; SUB r1, r0, #1; MAX r1, r1, #0; SET_OP s1, s1, #0; \
        LOAD r4, #0; LOAD r2, #256; MUL r2, r2, #256; ADD r2, r2, #1; \
        TAKE_TOP s0, ctx.controller, r2; FOR_EACH_IN r3, s0, #17; TEST r4, #0, r3; \
        MOVE r3, #5, #0; SET_ADD s1, r3, #0; JUMP_IF_NOT r4, #8; GET r4, r3, #3; \
        SET_ADD s0, r3, #0; CAST s0, #3, r1; MOVE_SET s1, #1024, #1024; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 107.1b, 608.2h: a computed discover number is read once, clamped at 0
/// (a creature with toughness below 0 gives 0, else no card passes and the
/// library is exiled), and the search's filter and the free cast name that
/// one register.
#[test]
fn discover_of_a_computed_number_reads_it_once_and_clamps_it() {
    let n = || {
        Value::Expr(Box::new(Expr::Of(
            Prop::Toughness,
            gx_ir::filter::ObjRef::Source,
        )))
    };
    let f = Filter::AllOf(vec![
        Filter::Not(Box::new(Filter::Type(CardType::Land))),
        Filter::Compare(Prop::ManaValue, gx_ir::value::Cmp::Le, n()),
    ]);
    let l = Library::RevealUntilRest {
        player: PlayerRef::You,
        filter: f,
        to: HAND,
        rest: Rest::Bottom,
        cast_free: Some(n()),
        into: 0,
    };
    let ops = ops_of(&body(vec![l]));
    let text = "GET r0, ctx.self, #2; ADD r1, r0, #0; MAX r1, r1, #0; SET_OP s1, s1, #0; \
        LOAD r4, #0; LOAD r2, #256; MUL r2, r2, #256; ADD r2, r2, #1; \
        TAKE_TOP s0, ctx.controller, r2; FOR_EACH_IN r3, s0, #19; TEST r4, #0, r3; \
        MOVE r3, #5, #0; SET_ADD s1, r3, #0; JUMP_IF_NOT r4, #8; SET_ADD s1, r3, #1; \
        GET r4, r3, #3; SET_ADD s0, r3, #0; CAST s0, #3, r1; MOVE r3, #1, #0; \
        MOVE_SET s1, #1024, #1024; MUL r5, r1, #256; ADD r5, r5, #24; \
        DESIGNATE ctx.controller, #35, r5; RET";
    assert_eq!(ops, want(text));
}

/// CR 702.85a: the bottom takes a found card only with the rest on the bottom
/// too.
#[test]
fn a_bottom_destination_needs_the_rest_on_the_bottom() {
    assert_eq!(
        refusal(reveal(
            PlayerRef::You,
            BOTTOM,
            Rest::Exile,
            Some(Value::Fixed(3))
        )),
        "engine:reveal until cast destination"
    );
}

/// CR 701.20a, 118.9: the rest stay in exile: no last move.
#[test]
fn the_rest_stay_in_exile() {
    let b = body(vec![reveal(
        PlayerRef::You,
        HAND,
        Rest::Exile,
        Some(Value::Fixed(5)),
    )]);
    let text = format!("{DISCOVER}; RET");
    assert_eq!(ops_of(&b), want(&text));
}

/// CR 701.57a, 608.2h: a later read of the discovered card's mana value is the
/// register the discover kept it in; with no discover before it, it refuses.
#[test]
fn the_found_cards_mana_value_reads_the_kept_register() {
    let found = Value::Expr(Box::new(Expr::Sub(
        Value::Fixed(10),
        Value::Expr(Box::new(Expr::Sum(Prop::ManaValue, ObjSet::Found(0)))),
    )));
    let you = PlayerSet::One(PlayerRef::You);
    let mut b = body(vec![reveal(
        PlayerRef::You,
        HAND,
        Rest::Bottom,
        Some(Value::Fixed(5)),
    )]);
    b.effects.push(Effect::GainLife(you, found.clone()));
    let text = format!(
        "{DISCOVER}; MOVE_SET s1, #1024, #1024; LOAD r3, #5; MUL r3, r3, #256; ADD r3, r3, #24; \
         DESIGNATE ctx.controller, #35, r3; SUB r3, #10, r2; MAX r3, r3, #0; \
         GAIN_LIFE ctx.controller, r3; RET"
    );
    assert_eq!(ops_of(&b), want(&text));
    let alone = Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(you, found)],
        ..Default::default()
    };
    assert_eq!(
        compile(&alone, &Subtypes::default()).expect_err("refuses"),
        "compile:found card without discover"
    );
}

/// CR 701.20a: the found card to the hand and the rest to the graveyard
/// (a reveal that is not a discover): the found card leaves `s1` first.
#[test]
fn the_found_card_to_hand_and_the_rest_to_the_graveyard() {
    let b = body(vec![reveal(PlayerRef::You, HAND, Rest::Graveyard, None)]);
    let text = "SET_OP s1, s1, #0; LOAD r0, #256; MUL r0, r0, #256; ADD r0, r0, #1; \
        TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #12; REVEAL r1, #255; \
        SET_ADD s1, r1, #0; TEST r2, #0, r1; JUMP_IF_NOT r2, #3; SET_ADD s1, r1, #1; \
        MOVE r1, #1, #1024; MOVE_SET s1, #3, #0; RET";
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
        PUT_ONTO_BATTLEFIELD r1, ctx.controller, #0; MOVE_SET s1, #1024, #1024; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 110.2a, 701.20a: from each opponent's library, the found card enters
/// under that player or under you, and the rest stay for a later shuffle.
#[test]
fn the_found_card_of_another_library_enters_under_the_named_player() {
    for (to, under) in [
        (Dest::BattlefieldUnderOwner, "r0"),
        (Dest::Battlefield, "ctx.controller"),
    ] {
        let b = Body {
            effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
                binding: 0,
                seats: Seats::Opponents,
                body: vec![Effect::Library(Box::new(reveal(
                    PlayerRef::Bound(0),
                    to,
                    Rest::Stay,
                    None,
                )))],
            }))],
            ..Default::default()
        };
        let text = format!(
            "FOR_EACH_SEAT r0, #1, #14; SET_OP s1, s1, #0; LOAD r1, #256; \
             MUL r1, r1, #256; ADD r1, r1, #1; TAKE_TOP s0, r0, r1; \
             FOR_EACH_IN r2, s0, #13; REVEAL r2, #255; SET_ADD s1, r2, #0; \
             TEST r3, #0, r2; JUMP_IF_NOT r3, #4; SET_ADD s1, r2, #1; \
             PUT_ONTO_BATTLEFIELD r2, {under}, #0; NEXT #0; RET"
        );
        assert_eq!(ops_of(&b), want(&text));
    }
}

/// CR 701.20a: with no cast the rest are exiled once the found card is put,
/// not as they are revealed.
#[test]
fn the_rest_are_exiled_after_the_found_card_is_put() {
    let b = body(vec![reveal(PlayerRef::You, HAND, Rest::Exile, None)]);
    let text = "SET_OP s1, s1, #0; LOAD r0, #256; MUL r0, r0, #256; ADD r0, r0, #1; \
        TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #12; REVEAL r1, #255; \
        SET_ADD s1, r1, #0; TEST r2, #0, r1; JUMP_IF_NOT r2, #3; SET_ADD s1, r1, #1; \
        MOVE r1, #1, #1024; MOVE_SET s1, #5, #0; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 401.4, 608.2h: every revealed card to the bottom in the order the player
/// picks, one at a time, and the found card's mana value kept for a later read.
/// One card alone goes there seen by all (bit 10 of the move, CR 401.2).
#[test]
fn the_bottom_in_a_picked_order_keeps_the_found_cards_mana_value() {
    let mut b = body(vec![reveal(PlayerRef::You, BOTTOM, Rest::BottomChosen, None)]);
    b.effects.push(Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Expr(Box::new(Expr::Sum(Prop::ManaValue, ObjSet::Found(0)))),
    ));
    let text = "SET_OP s1, s1, #0; LOAD r2, #0; LOAD r0, #256; MUL r0, r0, #256; ADD r0, r0, #1; \
        TAKE_TOP s0, ctx.controller, r0; FOR_EACH_IN r1, s0, #12; REVEAL r1, #255; \
        SET_ADD s1, r1, #0; TEST r2, #0, r1; JUMP_IF_NOT r2, #4; GET r2, r1, #3; \
        COUNT_SET r3, s1, #0; LE r3, r3, #1; JUMP_IF_NOT r3, #17; \
        MOVE_SET s1, #256, #1024; JUMP #38; LOAD r4, #33025; \
        SEARCH r4, #10, ctx.controller; COUNT_SET r3, s0, #0; JUMP_IF_NOT r3, #32; \
        SET_OP s1, s0, #3; MOVE_SET s0, #256, #0; BATCH_OPEN; FOR_EACH_IN r3, s0, #27; \
        LOOK_AT r3, ctx.controller; NEXT #24; BATCH_CLOSE; COUNT_SET r3, s1, #0; LE r3, r3, #1; \
        JUMP_IF r3, #32; JUMP #18; MOVE_SET s1, #256, #0; BATCH_OPEN; FOR_EACH_IN r3, s1, #37; \
        LOOK_AT r3, ctx.controller; NEXT #34; BATCH_CLOSE; GAIN_LIFE ctx.controller, r2; RET";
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
    // A cast and an order picked by the player (CR 401.4) are not built together.
    assert_eq!(
        refusal(reveal(
            PlayerRef::You,
            BOTTOM,
            Rest::BottomChosen,
            Some(Value::Fixed(3))
        )),
        "engine:reveal until rest chosen"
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
