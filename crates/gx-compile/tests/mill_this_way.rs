//! Compiling "if a land card was milled this way" (CR 701.17a, 608.2c, 400.7j):
//! `ObjSet::MovedWhere(i, f)` counted over the cards effect `i`'s mill took.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, ChooseCards, Counter, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value;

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

fn mill(who: PlayerSet) -> Effect {
    Effect::Mill(who, Value::Fixed(2))
}

fn lands(i: u8) -> Value {
    Value::Count(Box::new(ObjSet::MovedWhere(
        i,
        Box::new(Filter::Type(CardType::Land)),
    )))
}

fn counters(count: Value) -> Effect {
    Effect::AddCounters {
        on: ObjSet::One(ObjRef::Source),
        counter: Counter::PlusOne,
        count,
    }
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// CR 701.17a, 400.7j: the top cards go to a register, then to the graveyard in one batch.
#[test]
fn a_counted_mill_collects_what_it_moves() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::You)),
        counters(lands(0)),
    ])
    .expect("compiles");
    let want = assemble_text("TAKE_TOP s0, ctx.controller, #2\nMOVE_SET s0, #4099, #5\nRET")
        .expect("assembles");
    assert_eq!(format!("{:?}", &got.ops[..2]), format!("{:?}", &want[..2]));
    let k = codes(&got);
    let test = assemble_text("TEST r0, #0, r0").expect("assembles")[0].code();
    assert!(k.contains(&test), "a TEST per member: {k:?}");
}

/// A mill nothing reads keeps its one op.
#[test]
fn an_unread_mill_is_unchanged() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::You)),
        counters(Value::Fixed(1)),
    ])
    .expect("compiles");
    let want = assemble_text("MILL ctx.controller, #2\nRET").expect("assembles");
    assert_eq!(format!("{:?}", got.ops[0]), format!("{:?}", want[0]));
    assert!(!codes(&got).contains(&0x56), "no MOVE_SET");
}

/// An unsupported player set and a read with no mill each refuse by name.
#[test]
fn the_unbuilt_shapes_refuse() {
    for e in [
        compile(vec![
            mill(PlayerSet::Opponents(PlayerRef::Target(0))),
            counters(lands(0)),
        ]),
        compile(vec![counters(lands(0))]),
    ] {
        assert_eq!(e.expect_err("refuses"), "compile:this way set");
    }
}

/// `ChooseCards` of the cards effect 0 milled, to the hand.
fn choose_milled(player: PlayerRef) -> Effect {
    Effect::ChooseCards(Box::new(ChooseCards {
        player,
        set: ObjSet::MovedWhere(0, Box::new(Filter::Type(CardType::Creature))),
        n: 1,
        upto: false,
        to: Some(Destination::Hand),
        tapped: false,
    }))
}

/// CR 608.2c, 608.2d: the choice reads the milled set, with the set bit of its
/// count word, and the pick moves to the hand.
#[test]
fn a_milled_choice_reads_the_set_register() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::You)),
        choose_milled(PlayerRef::You),
    ])
    .expect("compiles");
    let choose = assemble_text("CHOOSE_HAND r0, #0, r0").expect("assembles")[0].code();
    let k = codes(&got);
    assert!(k.contains(&choose), "{k:?}");
    assert!(
        got.words
            .contains(&gx_prog::op::choose_hand::pack(1, 1, gx_prog::op::choose_hand::SET)),
        "the SET mode word: {:?}",
        got.words
    );
}

/// CR 608.2c, 608.2d: your choice among the cards another player milled is one pick of that same set.
#[test]
fn your_choice_of_another_players_mill_reads_their_cards() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::Target(0))),
        choose_milled(PlayerRef::You),
    ])
    .expect("compiles");
    let take = assemble_text("TAKE_TOP s0, r0, #2").expect("assembles");
    assert_eq!(format!("{:?}", got.ops[0]), format!("{:?}", take[0]));
    let choose = assemble_text("CHOOSE_HAND r0, #0, r0").expect("assembles")[0].code();
    assert_eq!(codes(&got).iter().filter(|k| **k == choose).count(), 1);
    assert!(
        got.words
            .contains(&gx_prog::op::choose_hand::pack(1, 1, gx_prog::op::choose_hand::SET)),
        "the SET mode word: {:?}",
        got.words
    );
}

/// A choice by another player or over no mill refuses.
#[test]
fn a_milled_choice_by_anyone_else_refuses() {
    for e in [
        compile(vec![
            mill(PlayerSet::One(PlayerRef::You)),
            choose_milled(PlayerRef::Target(0)),
        ]),
        compile(vec![choose_milled(PlayerRef::You)]),
    ] {
        assert_eq!(e.expect_err("refuses"), "compile:this way set");
    }
}

/// CR 608.2c, 608.2d: a milled choice copies the set register so a later count
/// or choice over the same mill still reads the milled set.
#[test]
fn a_milled_choice_preserves_set_for_later_read() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::You)),
        choose_milled(PlayerRef::You),
        counters(lands(0)),
    ])
    .expect("second read after milled choice compiles");
    let test = assemble_text("TEST r0, #0, r0").expect("assembles")[0].code();
    assert!(codes(&got).contains(&test), "count still tests milled set");
}

/// CR 608.2c, 400.7j: moving all milled cards matching a filter to hand compiles.
#[test]
fn a_milled_move_all_matching_compiles() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::You)),
        Effect::Move(
            ObjSet::MovedWhere(0, Box::new(Filter::Type(CardType::Creature))),
            Destination::Hand,
        ),
    ])
    .expect("Move(MovedWhere) compiles");
    let test = assemble_text("TEST r0, #0, r0").expect("assembles")[0].code();
    assert!(codes(&got).contains(&test), "filters milled cards");
}

/// CR 701.17a, 608.2c: "Each player mills N cards" read by a milled count compiles.
#[test]
fn each_player_mill_with_milled_count_compiles() {
    let got = compile(vec![mill(PlayerSet::All), counters(lands(0))])
        .expect("Mill(All) with milled count compiles");
    let test = assemble_text("TEST r0, #0, r0").expect("assembles")[0].code();
    assert!(codes(&got).contains(&test));
}

/// CR 608.2c, 400.7j: Sum and Most of mana value over cards milled this way compile.
#[test]
fn a_milled_sum_and_most_mana_value_compiles() {
    for expr in [
        Expr::Sum(Prop::ManaValue, ObjSet::Moved(0)),
        Expr::Most(Prop::ManaValue, ObjSet::Moved(0)),
    ] {
        let got = compile(vec![
            mill(PlayerSet::One(PlayerRef::You)),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Expr(Box::new(expr))),
        ])
        .expect("aggregate over milled cards compiles");
        let get = assemble_text("GET r0, r0, #0").expect("assembles")[0].code();
        assert!(codes(&got).contains(&get));
    }
}

/// CR 608.2d, 701.17a: an unfiltered `ChooseCards` over `Moved(0)` compiles.
#[test]
fn a_milled_bare_choice_compiles() {
    let got = compile(vec![
        mill(PlayerSet::One(PlayerRef::You)),
        Effect::ChooseCards(Box::new(ChooseCards {
            player: PlayerRef::You,
            set: ObjSet::Moved(0),
            n: 1,
            upto: false,
            to: Some(Destination::Hand),
            tapped: false,
        })),
    ])
    .expect("bare milled choice compiles");
    let choose = assemble_text("CHOOSE_HAND r0, #0, r0").expect("assembles")[0].code();
    assert!(codes(&got).contains(&choose));
}

/// CR 400.7j, 701.9c: a move of the cards a discard set holds skips one a
/// replacement put into a library (a hidden zone): the member test is in the
/// compiled filter words, which a move of a milled set does not carry.
#[test]
fn a_discarded_move_skips_a_card_in_a_library() {
    use gx_ir::discard::Discard;
    let discard = Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::One(PlayerRef::You),
        count: Value::Fixed(2),
        random: false,
    }));
    let moved = Effect::Move(
        ObjSet::MovedWhere(0, Box::new(Filter::Type(CardType::Land))),
        Destination::Hand,
    );
    let got = compile(vec![discard, moved.clone()]).expect("compiles");
    let not_library = gx_compile::filter::compile_x(
        &Filter::AllOf(vec![
            Filter::Not(Box::new(Filter::Zone(gx_ir::filter::Zone::Library))),
            Filter::Type(CardType::Land),
        ]),
        gx_compile::filter::Site::Routine,
        &Subtypes::default(),
    )
    .expect("filter compiles");
    let mut want = vec![0; not_library.words()];
    not_library.encode(&mut want);
    assert!(
        got.words.windows(want.len()).any(|w| w == want.as_slice()),
        "the move tests not-in-library: {:?}",
        got.words
    );
}

/// CR 701.17c, 614.6: a read finds a milled card in a graveyard or in exile; a filter that
/// names the graveyard first ("put into a graveyard this way") finds it there only.
#[test]
fn a_milled_card_is_found_in_exile_unless_the_words_name_the_graveyard() {
    let land = || Filter::Type(CardType::Land);
    let grave = || Filter::Zone(Zone::Graveyard);
    let words = |f: Filter| {
        let set = ObjSet::MovedWhere(0, Box::new(f));
        let count = counters(Value::Count(Box::new(set)));
        compile(vec![mill(PlayerSet::One(PlayerRef::You)), count]).expect("compiles").words
    };
    let named = words(Filter::AllOf(vec![grave(), land()]));
    let found = words(land());
    // Exile is one more filter word, and the graveyard is not added twice.
    assert!(found.len() > named.len(), "{found:?} / {named:?}");
}
