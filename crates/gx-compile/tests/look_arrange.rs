//! `Library::LookArrange` and `PutFoundOnTop` compile to the ops
//! `routine::m1p_look` documents (CR 701.20a, 701.20e, 401.4, 701.23a): the
//! same text the scenarios `701/look-at-the-top-and-keep-the-rest-on-top` and
//! `701/reveal-the-top-x-put-any-number-the-rest-to-the-graveyard` run, and
//! each refusal.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::change::Change;
use gx_ir::keyword::Keyword;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Prop, Zone};
use gx_ir::library::{Dest, Library, Rest, Take};
use gx_ir::value::{Cmp, Value};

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

fn arrange(n: Value, take: Take, to: Dest, rest: Rest) -> Library {
    Library::LookArrange {
        player: PlayerRef::You,
        n,
        pick: in_library(CardType::Creature),
        take,
        reveal: true,
        to,
        tapped: false,
        rest,
    }
}

fn search(max: u8) -> Library {
    Library::Search {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        filter: in_library(CardType::Land),
        max,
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

const HAND: Dest = Dest::Zone(Destination::Hand);

/// CR 701.20e, 401.4: the one card not taken stays on top: no op moves it.
#[test]
fn rest_on_top_of_one_card_moves_nothing() {
    let b = body(vec![arrange(
        Value::Fixed(1),
        Take::UpTo(1),
        HAND,
        Rest::Top,
    )]);
    let text = "TAKE_TOP s1, ctx.controller, #1; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; LOAD r1, #32769; \
        SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; BATCH_OPEN; \
        FOR_EACH_IN r0, s0, #13; REVEAL r0, #255; NEXT #10; BATCH_CLOSE; \
        MOVE_SET s0, #1, #1024; RET";
    assert_eq!(ops_of(&b), want(text));
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    assert!(c.library);
}

/// CR 701.20a: X cards revealed (each of them, to every player), any number to
/// the battlefield, the rest to the graveyard; the pick reads X. A card still in the library
/// after the put, which could not enter, is one of the rest (CR 303.4g).
#[test]
fn reveal_top_x_reveals_every_card_any_number_rest_to_graveyard() {
    let le_x = Filter::Compare(Prop::ManaValue, Cmp::Le, Value::X);
    let l = Library::RevealArrange {
        player: PlayerRef::You,
        n: Value::X,
        pick: Filter::AllOf(vec![Filter::Type(CardType::Creature), le_x]),
        take: Take::Any,
        to: Dest::Battlefield,
        tapped: false,
        rest: Rest::Graveyard,
    };
    let b = body(vec![l]);
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    assert!(c.x, "the routine reads X");
    let text = "TAKE_TOP s1, ctx.controller, ctx.x; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        REVEAL r0, #255; NEXT #2; BATCH_CLOSE; LOAD r1, #33023; \
        SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; BATCH_OPEN; \
        FOR_EACH_IN r0, s0, #13; PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0; NEXT #10; \
        BATCH_CLOSE; FOR_EACH_IN r0, s0, #19; TEST r2, #12, r0; JUMP_IF_NOT r2, #18; \
        SET_ADD s1, r0, #0; NEXT #14; MOVE_SET s1, #3, #0; RET";
    assert_eq!(format!("{:?}", c.ops), want(text));
}

/// CR 701.20a, 110.2a: the target's owner reveals their top card and must
/// put it onto the battlefield, under their control, when it passes: the
/// choice's minimum is one (`#33025`), asked of that player.
#[test]
fn a_mandatory_take_from_the_owners_library() {
    let b = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![Effect::Library(Box::new(Library::RevealArrange {
            player: PlayerRef::OwnerOf(ObjRef::Target(0)),
            n: Value::Fixed(1),
            pick: in_library(CardType::Creature),
            take: Take::Exactly(1),
            to: Dest::Battlefield,
            tapped: false,
            rest: Rest::Top,
        }))],
        ..Default::default()
    };
    // `GET r1, r0, #5`: the target's owner (prop 5).
    let text = "GET r1, r0, #5; TAKE_TOP s1, r1, #1; BATCH_OPEN; FOR_EACH_IN r2, s1, #6; \
        REVEAL r2, #255; NEXT #3; BATCH_CLOSE; LOAD r3, #33025; SEARCH r3, #0, r1; \
        SET_OP s1, s0, #3; BATCH_OPEN; FOR_EACH_IN r2, s0, #14; \
        PUT_ONTO_BATTLEFIELD r2, r1, #0; NEXT #11; BATCH_CLOSE; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 608.2d, 701.20a, 401.4: a reveal that takes every card that passes
/// (`Exactly(255)`, more than a look holds) asks nothing: the passing cards go
/// into `s0` by a `TEST` loop, with no `SEARCH`, and the rest to the bottom at
/// random, with a card that could not enter (CR 303.4g).
#[test]
fn a_take_of_every_card_that_passes_asks_nothing() {
    let b = body(vec![Library::RevealArrange {
        player: PlayerRef::You,
        n: Value::Fixed(3),
        pick: in_library(CardType::Creature),
        take: Take::Exactly(255),
        to: Dest::Battlefield,
        tapped: true,
        rest: Rest::Bottom,
    }]);
    let text = "TAKE_TOP s1, ctx.controller, #3; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        REVEAL r0, #255; NEXT #2; BATCH_CLOSE; SET_OP s0, s0, #0; FOR_EACH_IN r0, s1, #12; \
        TEST r1, #0, r0; JUMP_IF_NOT r1, #11; SET_ADD s0, r0, #0; NEXT #7; \
        SET_OP s1, s0, #3; BATCH_OPEN; FOR_EACH_IN r0, s0, #17; \
        PUT_ONTO_BATTLEFIELD r0, ctx.controller, #1; NEXT #14; BATCH_CLOSE; \
        FOR_EACH_IN r0, s0, #23; TEST r2, #10, r0; JUMP_IF_NOT r2, #22; SET_ADD s1, r0, #0; \
        NEXT #18; MOVE_SET s1, #1024, #1024; RET";
    assert_eq!(ops_of(&b), want(text));
}

#[test]
fn rest_on_the_bottom_is_a_random_bottom() {
    let b = body(vec![arrange(
        Value::Fixed(3),
        Take::UpTo(1),
        HAND,
        Rest::Bottom,
    )]);
    let text = "TAKE_TOP s1, ctx.controller, #3; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; LOAD r1, #32769; \
        SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; BATCH_OPEN; \
        FOR_EACH_IN r0, s0, #13; REVEAL r0, #255; NEXT #10; BATCH_CLOSE; \
        MOVE_SET s0, #1, #1024; MOVE_SET s1, #1024, #1024; RET";
    assert_eq!(ops_of(&b), want(text));
}

#[test]
fn rest_to_the_graveyard_is_one_move() {
    let b = body(vec![arrange(
        Value::Fixed(4),
        Take::Any,
        HAND,
        Rest::Graveyard,
    )]);
    let text = "TAKE_TOP s1, ctx.controller, #4; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; LOAD r1, #33023; \
        SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; BATCH_OPEN; \
        FOR_EACH_IN r0, s0, #13; REVEAL r0, #255; NEXT #10; BATCH_CLOSE; \
        MOVE_SET s0, #1, #1024; MOVE_SET s1, #3, #0; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 608.2c, 401.4, 614.6: a later count of the cards put into the graveyard
/// this way reads the set the rest's move left, counted after the move.
#[test]
fn the_rest_to_the_graveyard_is_counted_afterwards() {
    let mut b = body(vec![arrange(Value::Fixed(4), Take::Any, HAND, Rest::Graveyard)]);
    b.effects.push(Effect::GainLife(
        gx_ir::filter::PlayerSet::One(PlayerRef::You),
        Value::Count(Box::new(ObjSet::Moved(0))),
    ));
    // The rest's move, then the count of the set it left.
    let pair = want("MOVE_SET s1, #3, #0; COUNT_SET r0, s1, #0");
    let pair = pair.trim_start_matches('[').trim_end_matches(']');
    // The assembler pads the text with one empty op.
    let pair = pair.trim_end_matches(", Op { opcode: 0, modes: 0, a: 0, b: 0, c: 0 }");
    let ops = ops_of(&b);
    assert!(ops.contains(pair), "{ops}");
}

/// CR 107.1b: looking at no cards, or a negative number, does nothing.
#[test]
fn a_look_at_zero_or_fewer_cards_has_no_ops() {
    for n in [0, -1] {
        let b = body(vec![arrange(
            Value::Fixed(n),
            Take::UpTo(1),
            HAND,
            Rest::Top,
        )]);
        assert_eq!(ops_of(&b), want("RET"), "n {n}");
    }
}

/// CR 701.23a, 401.4: the card a search found goes on top of the library.
#[test]
fn a_found_card_is_put_on_top() {
    let b = body(vec![
        search(1),
        Library::Shuffle(gx_ir::filter::PlayerSet::One(PlayerRef::You)),
        Library::PutFoundOnTop(0),
    ]);
    let text = "LOAD r0, #1; SEARCH r0, #0, ctx.controller; SHUFFLE ctx.controller; MOVE_SET s0, #0, #0; \
        BATCH_OPEN; FOR_EACH_IN r0, s0, #8; LOOK_AT r0, ctx.controller; NEXT #5; BATCH_CLOSE; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 701.23a, 401.4: several cards a search found go on top in the searcher's order.
#[test]
fn several_found_cards_put_on_top_are_ordered() {
    let b = body(vec![
        search(2),
        Library::Shuffle(gx_ir::filter::PlayerSet::One(PlayerRef::You)),
        Library::PutFoundOnTop(0),
    ]);
    let text = "LOAD r0, #2; SEARCH r0, #0, ctx.controller; SHUFFLE ctx.controller; SET_OP s1, s0, #1; \
        COUNT_SET r0, s1, #0; LE r0, r0, #1; JUMP_IF r0, #22; LOAD r1, #33025; \
        SEARCH r1, #10, ctx.controller; COUNT_SET r0, s0, #0; JUMP_IF_NOT r0, #22; \
        SET_OP s1, s0, #3; MOVE_SET s0, #0, #0; BATCH_OPEN; FOR_EACH_IN r0, s0, #17; \
        LOOK_AT r0, ctx.controller; NEXT #14; BATCH_CLOSE; COUNT_SET r0, s1, #0; LE r0, r0, #1; \
        JUMP_IF r0, #22; JUMP #8; MOVE_SET s1, #0, #0; BATCH_OPEN; FOR_EACH_IN r0, s1, #27; \
        LOOK_AT r0, ctx.controller; NEXT #24; BATCH_CLOSE; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 701.23a, 401.4: when another player searches for up to two cards and puts
/// them on top, `found_on_top` computes that searcher's seat before `order_rest`
/// allocates scratch registers, so the ordering `SEARCH` asks that seat.
#[test]
fn another_searcher_orders_several_found_cards_on_top() {
    let who = PlayerRef::ControllerOf(ObjRef::Target(0));
    let b = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![
            Effect::Library(Box::new(Library::Search {
                searcher: who,
                owner: who,
                filter: in_library(CardType::Land),
                max: 2,
                exact: false,
                into: 0,
            })),
            Effect::Library(Box::new(Library::Shuffle(
                gx_ir::filter::PlayerSet::One(who),
            ))),
            Effect::Library(Box::new(Library::PutFoundOnTop(0))),
        ],
        ..Default::default()
    };
    let text = "GET r1, r0, #4; LOAD r2, #2; SEARCH r2, #0, r1; GET r1, r0, #4; SHUFFLE r1; \
        GET r1, r0, #4; SET_OP s1, s0, #1; COUNT_SET r2, s1, #0; LE r2, r2, #1; JUMP_IF r2, #25; \
        LOAD r3, #33025; SEARCH r3, #10, r1; COUNT_SET r2, s0, #0; JUMP_IF_NOT r2, #25; \
        SET_OP s1, s0, #3; MOVE_SET s0, #0, #0; BATCH_OPEN; FOR_EACH_IN r2, s0, #20; \
        LOOK_AT r2, r1; NEXT #17; BATCH_CLOSE; COUNT_SET r2, s1, #0; LE r2, r2, #1; \
        JUMP_IF r2, #25; JUMP #11; MOVE_SET s1, #0, #0; BATCH_OPEN; FOR_EACH_IN r2, s1, #30; \
        LOOK_AT r2, r1; NEXT #27; BATCH_CLOSE; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 701.23a, 401.4: after an earlier one-card search completes, a second search
/// for up to two cards puts them on top in order (tracking `last_search`, not the
/// first `SEARCH` line in `t.lines`).
#[test]
fn a_second_search_for_several_cards_after_a_one_card_search_orders_on_top() {
    let b = body(vec![
        search(1),
        Library::PutFoundOnTop(0),
        search(2),
        Library::Shuffle(gx_ir::filter::PlayerSet::One(PlayerRef::You)),
        Library::PutFoundOnTop(0),
    ]);
    let text = "LOAD r0, #1; SEARCH r0, #0, ctx.controller; MOVE_SET s0, #0, #0; BATCH_OPEN; \
        FOR_EACH_IN r0, s0, #7; LOOK_AT r0, ctx.controller; NEXT #4; BATCH_CLOSE; LOAD r0, #2; \
        SEARCH r0, #10, ctx.controller; SHUFFLE ctx.controller; SET_OP s1, s0, #1; \
        COUNT_SET r0, s1, #0; LE r0, r0, #1; JUMP_IF r0, #30; LOAD r1, #33025; \
        SEARCH r1, #20, ctx.controller; COUNT_SET r0, s0, #0; JUMP_IF_NOT r0, #30; \
        SET_OP s1, s0, #3; MOVE_SET s0, #0, #0; BATCH_OPEN; FOR_EACH_IN r0, s0, #25; \
        LOOK_AT r0, ctx.controller; NEXT #22; BATCH_CLOSE; COUNT_SET r0, s1, #0; LE r0, r0, #1; \
        JUMP_IF r0, #30; JUMP #16; MOVE_SET s1, #0, #0; BATCH_OPEN; FOR_EACH_IN r0, s1, #35; \
        LOOK_AT r0, ctx.controller; NEXT #32; BATCH_CLOSE; RET";
    assert_eq!(ops_of(&b), want(text));
}

/// CR 401.4: the cards not taken go back on top, or on the bottom, one at a
/// time in the order the looker picks; with a take of none, all of them.
#[test]
fn rest_in_the_lookers_order() {
    let look = "TAKE_TOP s1, ctx.controller, #3; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; COUNT_SET r1, s1, #0; LE r1, r1, #1; \
        JUMP_IF r1, #24; LOAD r2, #33025; SEARCH r2, #0, ctx.controller; COUNT_SET r1, s0, #0; \
        JUMP_IF_NOT r1, #24; SET_OP s1, s0, #3; MOVE_SET s0, #Z, #0; BATCH_OPEN; \
        FOR_EACH_IN r1, s0, #19; LOOK_AT r1, ctx.controller; NEXT #16; BATCH_CLOSE; \
        COUNT_SET r1, s1, #0; LE r1, r1, #1; JUMP_IF r1, #24; JUMP #10; MOVE_SET s1, #Z, #0; \
        BATCH_OPEN; FOR_EACH_IN r1, s1, #29; LOOK_AT r1, ctx.controller; NEXT #26; BATCH_CLOSE; \
        RET";
    for (rest, zone) in [(Rest::Top, "0"), (Rest::BottomChosen, "256")] {
        let b = body(vec![arrange(Value::Fixed(3), Take::UpTo(0), HAND, rest)]);
        assert_eq!(ops_of(&b), want(&look.replace('Z', zone)));
    }
    // X cards looked at are ordered the same way.
    let x = body(vec![arrange(Value::X, Take::UpTo(0), HAND, Rest::Top)]);
    assert!(compile(&x, &Subtypes::default()).is_ok());
}

/// CR 107.1b, 608.2h: a number the game gives is computed once into a
/// register and is the count of cards taken from the top; a compare against X in
/// the pick of a spell still reads the announced X.
#[test]
fn a_number_the_game_gives_is_the_count() {
    let n = Value::Expr(Box::new(gx_ir::arith::Expr::Most(
        Prop::ManaValue,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Artifact),
        },
    )));
    let b = body(vec![arrange(n, Take::UpTo(1), HAND, Rest::BottomChosen)]);
    let c = compile(&b, &Subtypes::default()).expect("a counted look compiles");
    assert!(!c.x, "the count reads the game, not X");
    let mut x = arrange(Value::X, Take::Any, HAND, Rest::Bottom);
    if let Library::LookArrange { pick, .. } = &mut x {
        *pick = Filter::Compare(Prop::ManaValue, Cmp::Le, Value::X);
    }
    let c = compile(&body(vec![x]), &Subtypes::default()).expect("compiles");
    assert!(c.x, "reads X");
}

#[test]
fn each_refusal_is_named() {
    let many = arrange(Value::Fixed(256), Take::UpTo(1), HAND, Rest::Bottom);
    assert_eq!(refusal(&body(vec![many])), "engine:look amount");
    let mut other = arrange(Value::Fixed(2), Take::UpTo(1), HAND, Rest::Bottom);
    if let Library::LookArrange { player, .. } = &mut other {
        *player = PlayerRef::Target(0);
    }
    assert_eq!(refusal(&body(vec![other])), "engine:look another library");
    let two = body(vec![
        arrange(Value::Fixed(2), Take::UpTo(1), HAND, Rest::Bottom),
        search(1),
    ]);
    assert_eq!(refusal(&two), "engine:two library sets");
    let exile = arrange(
        Value::Fixed(2),
        Take::UpTo(1),
        Dest::Zone(Destination::LibraryBottom),
        Rest::Bottom,
    );
    assert_eq!(refusal(&body(vec![exile])), "engine:put zone");
    assert_eq!(
        refusal(&body(vec![Library::PutFoundOnTop(0)])),
        "compile:put found without search"
    );
    assert_eq!(
        refusal(&body(vec![search(1), Library::PutFoundOnTop(1)])),
        "compile:put found without search"
    );
}

/// The reveal that puts one creature card onto the battlefield with three
/// +1/+1 counters, the rest staying (CR 701.20a, 110.2a, 122.6, 614.1c), and the
/// grant that reads the arrival next (CR 608.2c, 611.2c): the picks are copied
/// to a free set register for the loop, `s0` collects the objects that arrive,
/// and `ADD_COUNTERS` stages the counters in the move's own batch (#257 is
/// `+1/+1 | ENTERING`).
#[test]
fn a_reveal_enters_a_card_with_counters_and_a_grant_reads_the_arrival() {
    let reveal = Library::RevealArrangeCounters {
        player: PlayerRef::You,
        n: Value::Fixed(10),
        pick: Filter::Type(CardType::Creature),
        take: Take::Exactly(1),
        tapped: false,
        counter: Counter::PlusOne,
        count: Value::Fixed(3),
        rest: Rest::Stay,
    };
    let b = body(vec![reveal.clone()]);
    let text = "TAKE_TOP s1, ctx.controller, #10; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
        REVEAL r0, #255; NEXT #2; BATCH_CLOSE; LOAD r1, #33025; \
        SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; SET_OP s2, s0, #1; \
        COLLECT_NEXT s0; BATCH_OPEN; FOR_EACH_IN r0, s2, #16; \
        PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0; ADD_COUNTERS r0, #257, #3; \
        NEXT #12; BATCH_CLOSE; RET";
    assert_eq!(ops_of(&b), want(text));
    let hexproof = Effect::Continuous(Continuous {
        duration: Duration::UntilYourNextTurn,
        changes: vec![Change::GrantKeyword(Keyword::Hexproof)],
        on: Recipient::Objects(ObjSet::Created(0)),
    });
    let with_grant = Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(reveal)), hexproof],
        ..Default::default()
    };
    let c = compile(&with_grant, &Subtypes::default()).expect("the grant reads the arrival");
    assert!(c.library);
}

/// The places a take and the rest go to in one move each: the graveyard, exile,
/// the top, the hand (CR 400.3, 400.7j). The move of a revealed card to the top says that all know it
/// there (bit 10, CR 401.2, 701.20a).
#[test]
fn a_take_and_the_rest_go_to_the_named_zones() {
    let rows = [
        (Destination::Graveyard, "3, #0", Rest::Exile, 5),
        (Destination::Exile, "5, #0", Rest::Hand, 1),
        (Destination::LibraryTop, "0, #1024", Rest::Graveyard, 3),
    ];
    for (to, taken, rest, left) in rows {
        let look = arrange(Value::Fixed(3), Take::UpTo(1), Dest::Zone(to), rest);
        assert_eq!(
            ops_of(&body(vec![look])),
            want(&format!(
                "TAKE_TOP s1, ctx.controller, #3; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
                 LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; LOAD r1, #32769; \
                 SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; BATCH_OPEN; \
                 FOR_EACH_IN r0, s0, #13; REVEAL r0, #255; NEXT #10; BATCH_CLOSE; \
                 MOVE_SET s0, #{taken}; MOVE_SET s1, #{left}, #0; RET"
            ))
        );
    }
}

/// A look at another player's library: the cards are that player's, and you look
/// at them and choose (CR 701.20e, 608.2d).
#[test]
fn a_look_at_another_library_is_yours_to_choose() {
    let look = Library::LookOther {
        library: PlayerRef::Target(0),
        n: Value::Fixed(3),
        pick: Filter::Any,
        take: Take::UpTo(1),
        to: Destination::Graveyard,
        rest: Rest::Exile,
    };
    let b = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![Effect::Library(Box::new(look))],
        ..Default::default()
    };
    assert_eq!(
        ops_of(&b),
        want(
            "TAKE_TOP s1, r0, #3; BATCH_OPEN; FOR_EACH_IN r1, s1, #5; \
             LOOK_AT r1, ctx.controller; NEXT #2; BATCH_CLOSE; LOAD r2, #32769; \
             SEARCH r2, #0, ctx.controller; SET_OP s1, s0, #3; \
             MOVE_SET s0, #3, #0; MOVE_SET s1, #5, #0; RET"
        )
    );
}
