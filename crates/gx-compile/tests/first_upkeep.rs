//! "At the beginning of your first upkeep" compiles (#6647; CR 503.1, 603.2,
//! 500.1): `TriggerEvent::FirstEachGame` around an upkeep is the upkeep row
//! with one more test, the turns the player whose upkeep it is has begun
//! (`cond::ACTIVE_TURNS` equal to 1). The first upkeep over every player (the
//! first of the game) and a first occurrence of any other event refuse.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::{cycling, layout};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Step, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{cond, seat};

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

fn step(step: Step, players: PlayerSet) -> TriggerEvent {
    TriggerEvent::Step { step, players }
}

fn first(ev: TriggerEvent) -> TriggerEvent {
    TriggerEvent::FirstEachGame(Box::new(ev))
}

fn row(ev: &TriggerEvent) -> Result<layout::TriggerRow, String> {
    layout::trigger_row(ev, &body(), &Subtypes::default())
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

/// CR 503.1, 500.1: the wrapper keeps the upkeep row's event and seat, and adds
/// the test of the turns begun.
#[test]
fn your_first_upkeep_is_the_upkeep_row_with_the_turn_test() {
    let plain = row(&step(Step::Upkeep, you())).expect("an upkeep row compiles");
    let wrapped = row(&first(step(Step::Upkeep, you()))).expect("a first upkeep compiles");
    assert_eq!((wrapped.on, wrapped.seat), (plain.on, plain.seat));
    assert_eq!(wrapped.seat, seat::YOU);
    assert_eq!(plain.cond.kind, cond::NONE);
    let c = wrapped.cond;
    assert_eq!(
        (c.kind, c.cmp, c.value),
        (cond::ACTIVE_TURNS, gx_prog::filter::cmp::EQ, 1)
    );
    assert_eq!(wrapped.ops, plain.ops, "the body is the same routine");
}

/// "Each opponent's first upkeep" is each opponent's own first: the same test
/// on the row that hears an opponent's upkeep.
#[test]
fn an_opponents_first_upkeep_is_their_own_first() {
    let theirs = PlayerSet::Opponents(PlayerRef::You);
    let r = row(&first(step(Step::Upkeep, theirs))).expect("compiles");
    assert_eq!((r.seat, r.cond.kind), (seat::OPPONENT, cond::ACTIVE_TURNS));
}

/// The first upkeep of the game is not each player's own first: refused.
#[test]
fn the_first_upkeep_of_the_game_refuses() {
    assert_eq!(
        row(&first(step(Step::Upkeep, PlayerSet::All))).err(),
        Some("engine:first upkeep of the game".to_string())
    );
}

/// Only an upkeep is wrapped, and only once.
#[test]
fn another_first_event_and_a_nested_wrapper_refuse() {
    assert_eq!(
        row(&first(step(Step::End, you()))).err(),
        Some("engine:first each game".to_string())
    );
    assert!(row(&first(first(step(Step::Upkeep, you())))).is_err());
}

/// The printed card of this shape (by Oracle id; it is outside the census pool
/// until its set is released, so no scenario can name it): its one trigger
/// lowers and compiles to an upkeep row of its owner that works in the command
/// zone alone (CR 113.6b) and tests the turns begun.
#[test]
fn the_printed_card_compiles_to_a_command_zone_row_with_the_turn_test() {
    let Some(dir) = ogram::default_dir() else {
        println!("first_upkeep: SKIP: {}", ogram::ABSENT);
        return;
    };
    let id = "71112e61-a9af-47a9-9798-5bace5b2886c";
    // A pool of this one card: the rule's pool does not hold it yet.
    let rel = Release::open(&dir)
        .expect("pinned release opens")
        .with_pool_ids([id.to_string()].into());
    let idx = Index::open(&rel).expect("index opens");
    let lowered = idx.lower_one(id).expect("lookup ok").expect("lowers");
    let row = layout::compile(&lowered.card, &Subtypes::default()).expect("compiles");
    let plain = row_of_upkeep();
    let firsts: Vec<_> = row.triggers.iter().filter(|t| t.on == plain.on).collect();
    assert_eq!(firsts.len(), 1, "one upkeep row");
    let t = firsts[0];
    assert_eq!(t.seat, seat::YOU);
    assert_eq!(t.zone, cycling::COMMAND_ALONE);
    assert_eq!(
        (t.cond.kind, t.cond.cmp, t.cond.value),
        (cond::ACTIVE_TURNS, gx_prog::filter::cmp::EQ, 1)
    );
}

fn row_of_upkeep() -> layout::TriggerRow {
    row(&step(Step::Upkeep, you())).expect("an upkeep row compiles")
}
