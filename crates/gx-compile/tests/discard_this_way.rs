//! Compiling a discard whose cards a later instruction reads (CR 701.9a,
//! 608.2c, 400.7j): the discarding player's pick goes to a set register, and
//! one `MOVE_SET` of cause discard puts it into the graveyard, so `Moved(i)`
//! and `MovedWhere(i, f)` read what was discarded. The same events as a plain
//! `DISCARD`: one move of cause discard for each card.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;

fn discard(players: PlayerSet, count: Value) -> Effect {
    cards(players, count, false)
}

fn cards(players: PlayerSet, count: Value, random: bool) -> Effect {
    Effect::Discard(Box::new(Discard::Cards {
        players,
        count,
        random,
    }))
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        effects,
        ..Default::default()
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn draw(count: Value) -> Effect {
    Effect::Draw(you(), count)
}

fn assert_ops(b: &Body, expect: &str) {
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    let c = routine::compile(b, &Subtypes::default()).expect("compiles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"), "{expect}");
}

fn refusal(b: &Body) -> String {
    routine::compile(b, &Subtypes::default()).expect_err("refuses")
}

fn count(s: ObjSet) -> Value {
    Value::Count(Box::new(s))
}

/// "Discard two cards, then draw as many cards as you discarded this way".
#[test]
fn a_discard_that_a_count_reads_leaves_its_cards_in_a_set() {
    let b = body(vec![
        discard(you(), Value::Fixed(2)),
        draw(count(ObjSet::Moved(0))),
    ]);
    assert_ops(
        &b,
        "ADD r0, ctx.controller, k1\nCHOOSE_HAND r0, #0, r0\nMOVE_SET s0, #3, #4\nCOUNT_SET r0, s0, #1\nDRAW ctx.controller, r0",
    );
}

/// The same discard with no later read stays the plain op (no cost change).
#[test]
fn a_discard_nobody_reads_is_the_plain_op() {
    let b = body(vec![discard(you(), Value::Fixed(2)), draw(Value::Fixed(2))]);
    assert_ops(
        &b,
        "DISCARD ctx.controller, #2, #0\nDRAW ctx.controller, #2",
    );
}

/// "For each land card discarded this way": the count tests the filter over the set.
#[test]
fn a_filtered_count_reads_the_set() {
    let lands = Filter::Type(CardType::Land);
    let b = body(vec![
        discard(you(), Value::Fixed(1)),
        draw(count(ObjSet::MovedWhere(0, Box::new(lands)))),
    ]);
    assert_ops(
        &b,
        "ADD r0, ctx.controller, k1\nCHOOSE_HAND r0, #0, r0\nMOVE_SET s0, #3, #4\nLOAD r0, #0\nFOR_EACH_IN r1, s0, #8\nTEST r2, #2, r1\nADD r0, r0, r2\nNEXT #4\nDRAW ctx.controller, r0",
    );
}

/// "Discard your hand": every card, no choice, collected as the set.
#[test]
fn discarding_the_hand_collects_the_hand() {
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(you()),
        filter: Filter::Any,
    };
    let b = body(vec![
        discard(you(), count(hand)),
        draw(count(ObjSet::Moved(0))),
    ]);
    assert_ops(
        &b,
        "SET_OP s0, s0, #0\nFOR_EACH_OBJ r0, #0, #4\nSET_ADD s0, r0, #0\nNEXT #1\nMOVE_SET s0, #3, #4\nCOUNT_SET r0, s0, #1\nDRAW ctx.controller, r0",
    );
}

/// Each player discarding a fixed count and one player discarding a computed
/// count (e.g. X) compile cleanly when read by a later instruction (CR 101.4,
/// 608.2c, 701.9a); multi-player computed counts still refuse.
#[test]
fn several_players_and_a_computed_count_compile() {
    let b = body(vec![
        discard(PlayerSet::All, Value::Fixed(1)),
        draw(count(ObjSet::Moved(0))),
    ]);
    assert!(routine::compile(&b, &Subtypes::default()).is_ok());
    let b = body(vec![
        discard(you(), Value::X),
        draw(count(ObjSet::Moved(0))),
    ]);
    assert!(routine::compile(&b, &Subtypes::default()).is_ok());
    let b = body(vec![
        discard(PlayerSet::All, Value::X),
        draw(count(ObjSet::Moved(0))),
    ]);
    assert_eq!(refusal(&b), "engine:discard this way count");
}

/// `Discard::ChosenFromHand` beside a live set register parks `s0` rather than
/// refusing (CR 608.2d, 701.9a).
#[test]
fn chosen_from_hand_beside_set_register_compiles() {
    let b = body(vec![
        discard(you(), Value::Fixed(1)),
        Effect::Discard(Box::new(Discard::ChosenFromHand {
            chooser: PlayerRef::You,
            from: PlayerRef::You,
            filter: Filter::Any,
            count: 1,
            reveal: true,
        })),
        draw(count(ObjSet::Moved(0))),
    ]);
    assert!(routine::compile(&b, &Subtypes::default()).is_ok());
}

/// "Choose one: discard your hand, then draw cards equal to the number
/// discarded this way": the mode's own effect 0 is the discard, so its read
/// names the mode's set, not the modal's (CR 700.2a, 608.2c, 400.7j).
#[test]
fn a_mode_reads_the_discard_of_its_own_effects() {
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(you()),
        filter: Filter::Any,
    };
    let mode = vec![
        discard(you(), count(hand)),
        draw(count(ObjSet::Moved(0))),
    ];
    let b = body(vec![Effect::Modal(Box::new(gx_ir::modal::Modal {
        modes: vec![(0, vec![draw(Value::Fixed(1))]), (0, mode)],
    }))]);
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let text = format!("{:?}", c.ops);
    // One `MOVE_SET` into the graveyard with the discard cause (opcode 86),
    // read by the mode's draw: the mode's own set register 0.
    assert_eq!(text.matches("opcode: 86, modes: 21, a: 0, b: 3, c: 4").count(), 1, "{text}");
}

/// Two modes each reading their own effect 0: neither reads the other's set.
#[test]
fn each_mode_reads_its_own_first_effect() {
    let mode = |n: i32| {
        vec![
            discard(you(), Value::Fixed(n)),
            draw(count(ObjSet::Moved(0))),
        ]
    };
    let b = body(vec![Effect::Modal(Box::new(gx_ir::modal::Modal {
        modes: vec![(0, mode(1)), (0, mode(2))],
    }))]);
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let text = format!("{:?}", c.ops);
    assert_eq!(text.matches("opcode: 86,").count(), 2, "{text}");
}

/// CR 701.9b, 101.4: a discard at random is the same op with 4 added to the
/// seats it names, for one player, each player and each opponent; one the
/// players choose keeps the op it had.
#[test]
fn a_random_discard_adds_its_flag_to_the_op() {
    let opponents = PlayerSet::Opponents(PlayerRef::You);
    for (players, chosen, random) in [
        (you(), 0, 4),
        (PlayerSet::All, 1, 5),
        (opponents, 2, 6),
    ] {
        for (at_random, flag) in [(false, chosen), (true, random)] {
            let b = body(vec![cards(players, Value::Fixed(2), at_random)]);
            assert_ops(&b, &format!("DISCARD ctx.controller, #2, #{flag}"));
        }
    }
}

/// CR 701.9b, 608.2c: one card discarded at random that a later instruction
/// reads is drawn into a set, and nobody is asked.
#[test]
fn a_random_discard_of_one_card_leaves_it_in_a_set() {
    let b = body(vec![
        cards(you(), Value::Fixed(1), true),
        draw(count(ObjSet::Moved(0))),
    ]);
    assert_ops(
        &b,
        "CHOOSE_RANDOM r0, #0, ctx.controller\nSET_OP s0, s0, #0\nSET_ADD s0, r0, #0\nMOVE_SET s0, #3, #4\nCOUNT_SET r0, s0, #1\nDRAW ctx.controller, r0",
    );
}

/// More than one is refused by name: the picks are not drawn apart.
#[test]
fn a_random_discard_of_two_a_count_reads_is_refused() {
    let b = body(vec![
        cards(you(), Value::Fixed(2), true),
        draw(count(ObjSet::Moved(0))),
    ]);
    assert_eq!(refusal(&b), "engine:discard random this way");
}
