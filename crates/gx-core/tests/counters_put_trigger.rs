//! The pending record of a counters-put trigger (CR 603.2, 122.1a): the
//! event's amount, the subject object, and — with the once-each-turn entry
//! flag — the pending flag the fold stamps `last_turn` from (CR 603.2h).
//! Hand-built rows; no card text.

gx_alloc::install!();

use gx_core::trigger::{Match, record};
use gx_state::event::emit::pflag;
use gx_state::event::{Event, EventKind as K};
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::trig_index::{condition, filter, flags};

fn entry(flags: u8) -> TrigEntry {
    TrigEntry {
        source: 0x0001_0001,
        ability: 0x3000,
        subject_filter: filter::PROGRAM,
        condition: condition::NONE,
        kind: K::AddCounters as u8,
        qualifier: 1,
        zones: 0,
        flags,
        row: 0,
    }
}

fn event() -> Event {
    Event::new(K::AddCounters, 3)
        .with_a(0x0001_0001)
        .with_c(1 | 3 << 8)
}

fn matched() -> Match {
    Match {
        entry: 0,
        row: 0,
        from: 0,
        ctl: 0,
        subject: 0x0001_0001,
        amount: 0,
    }
}

/// CR 122.1a: three +1/+1 counters, and the object they went on.
#[test]
fn the_pending_record_keeps_the_amount_and_the_subject() {
    let p = record(&entry(0), &event(), 3, &matched(), 0);
    assert_eq!(p.amount, 3);
    assert_eq!(p.subject, 0x0001_0001);
    assert_eq!(p.flags & pflag::ONCE_EACH_TURN, 0);
}

/// CR 603.2h: the once-each-turn entry flag reaches the pending record, so
/// the fold knows to stamp `last_turn`.
#[test]
fn a_once_each_turn_entry_sets_the_pending_flag() {
    let p = record(&entry(flags::ONCE_EACH_TURN), &event(), 3, &matched(), 0);
    assert_eq!(p.flags & pflag::ONCE_EACH_TURN, pflag::ONCE_EACH_TURN);
}
