//! A counters-put trigger's row (`TriggerEvent::CountersPut`, CR 603.2,
//! 122.1a) and its once-each-turn mark (CR 603.2h): the row keeps an inert
//! `On::Enter` carrier with the `counters` marker bits, the counter kind in
//! the row's `qualifier` (read by `gx-view::trig_index`), and no tally
//! condition. The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, cond, seat};

fn draw_one() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

fn row_of(event: TriggerEvent) -> Result<layout::TriggerRow, String> {
    layout::trigger_row(&event, &draw_one(), &Subtypes::default())
}

fn counters(counter: Counter) -> TriggerEvent {
    TriggerEvent::CountersPut {
        objects: Filter::SameObject(ObjRef::Source),
        counter,
        by: Some(PlayerSet::One(PlayerRef::You)),
    }
}

/// CR 603.2, 122.1a: the counters event compiles to the counters carrier
/// row, the source as its subject, and the "you" seat.
#[test]
fn a_counters_put_trigger_compiles_to_the_counters_row() {
    let row = row_of(counters(Counter::PlusOne)).expect("the trigger compiles");
    assert_eq!(row.on, On::Enter);
    assert_eq!(row.seat, seat::YOU);
    assert_eq!(row.this & layout::counters::THIS, layout::counters::THIS);
    assert_eq!(row.this & layout::counters::MINUS, 0);
    assert_eq!(row.this & layout::counters::ONCE, 0);
    assert_eq!(row.cond.kind, cond::NONE);
    assert!(!row.batch);
}

/// CR 122.1a: a -1/-1 counters event carries the other kind bit.
#[test]
fn minus_one_counters_carry_the_minus_mark() {
    let row = row_of(counters(Counter::MinusOne)).expect("the trigger compiles");
    assert_eq!(row.this & layout::counters::MINUS, layout::counters::MINUS);
}

/// CR 603.2h: a once-each-turn limit marks the row; it is not a tally
/// condition, because no per-seat tally counts counters.
#[test]
fn a_once_each_turn_limit_marks_the_row() {
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(counters(Counter::PlusOne)),
        1,
    ))
    .expect("the trigger compiles");
    assert_eq!(row.this & layout::counters::ONCE, layout::counters::ONCE);
    assert_eq!(row.cond.kind, cond::NONE);
}

/// CR 603.2h: the limit is once, so a larger count refuses rather than fire
/// on the wrong event.
#[test]
fn a_second_counters_put_each_turn_refuses() {
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(counters(Counter::PlusOne)),
            2,
        ))
        .err(),
        Some("engine:counters trigger limit".to_owned())
    );
}

fn last_removed(counter: Counter) -> TriggerEvent {
    TriggerEvent::LastCounterRemoved {
        objects: Filter::SameObject(ObjRef::Source),
        counter,
    }
}

/// CR 603.2, 122.1, 702.63a: the last-removal event compiles to the counters
/// carrier row with the last-removal mark, and no placement or minus mark.
#[test]
fn a_last_removal_trigger_carries_the_last_mark() {
    let row = row_of(last_removed(Counter::Time)).expect("the trigger compiles");
    assert_eq!(row.on, On::Enter);
    assert_eq!(row.this & layout::counters::THIS, layout::counters::THIS);
    assert_eq!(row.this & layout::counters::LAST, layout::counters::LAST);
    assert_eq!(row.this & layout::counters::MINUS, 0);
    assert_eq!(row.cond.kind, cond::NONE);
}

/// Only the time kind has a last-removal row; another kind refuses.
#[test]
fn a_last_removal_of_another_kind_refuses() {
    assert_eq!(
        row_of(last_removed(Counter::Lore)).err(),
        Some("engine:last counter kind".to_owned())
    );
}
