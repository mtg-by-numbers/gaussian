//! A counters-put program row becomes an index entry for `K::AddCounters`
//! (CR 603.2, 122.1a): the row's `counters` marker bits name the event and
//! the counter kind, and its once-each-turn bit sets the entry flag
//! (CR 603.2h). No card text.

gx_alloc::install!();

use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::EventKind;
use gx_view::sba_cand::counter;
use gx_view::trig_index::{counters, filter, flags, program_entry, put_each, removal_each};

/// A counters-put row with `this` markers and `once` as given.
fn row(this: u8) -> Trigger<'static> {
    Trigger {
        on: On::Enter,
        seat: seat::ANY,
        this: this::SOURCE | counters::THIS | this,
        filter: gx_prog::filter::Filter::ANY,
        effect: Spell::EMPTY,
    }
}

/// CR 122.1a: the entry hears `AddCounters`, with +1/+1 in its qualifier.
#[test]
fn a_counters_row_hears_add_counters() {
    let (e, zq) = program_entry(&row(0), 7);
    assert_eq!(e.kind, EventKind::AddCounters as u8);
    assert_eq!(e.qualifier, counter::PLUS_ONE);
    assert_eq!(e.subject_filter, filter::PROGRAM);
    assert_eq!(e.flags & flags::ONCE_EACH_TURN, 0);
    assert_eq!(e.flags & flags::BATCH, 0);
    assert_eq!(zq, 0);
}

/// CR 122.1a: the minus bit puts -1/-1 in the qualifier.
#[test]
fn a_minus_counter_row_hears_minus_one() {
    let (e, _) = program_entry(&row(counters::MINUS), 7);
    assert_eq!(e.qualifier, counter::MINUS_ONE);
}

/// CR 603.2h: the once bit is the entry's once-each-turn flag.
#[test]
fn a_once_each_turn_row_carries_the_flag() {
    let (e, _) = program_entry(&row(counters::ONCE), 7);
    assert_eq!(e.flags & flags::ONCE_EACH_TURN, flags::ONCE_EACH_TURN);
}

/// CR 603.2c: the each bit marks a placement row alone, and changes neither
/// what the row hears nor its flags; on a removal row it is a mode bit.
#[test]
fn an_each_counter_row_hears_every_counter_put() {
    let (e, _) = program_entry(&row(counters::EACH | counters::MINUS), 7);
    assert_eq!(e.kind, EventKind::AddCounters as u8);
    assert_eq!((e.qualifier, e.flags), (counter::MINUS_ONE, 0));
    assert!(put_each(row(counters::EACH).this) && !put_each(row(0).this));
    assert!(!removal_each(row(counters::EACH).this));
    assert!(!put_each(row(counters::EACH | 0x80).this));
    assert!(!put_each(this::FROM_GRAVEYARD));
}
