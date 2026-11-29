//! `TurnBegin` marks every seat whose this-turn tallies or attacked-seat
//! byte it cleared, so forward emit and rollback agree on the dirty seats
//! (CR 500.1, 500.7; 03 "Incremental behaviour"; D11).

gx_alloc::install!();

use gx_state::event::{EmitDerived, Event, EventKind as K, emit, facet};
use gx_state::journal::NoJournal;
use gx_state::store::n4;

type St = n4::Store;
type Dv = n4::Derived;

/// Seat 2 has a non-zero this-turn tally; the turn of seat 0 begins. Seat 2
/// was cleared, so its tally facets are dirty; seat 3, which had none, is
/// not.
#[test]
fn turn_begin_marks_the_seats_whose_tallies_it_cleared() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    g.history[2][1] = 3;
    {
        let mut r = EmitDerived::regions(&mut *d);
        for s in 0..n4::N {
            r.take_seat(s, u64::MAX);
        }
        assert_eq!(r.dirty_seat(2), 0);
    }
    let ev = Event::new(K::TurnBegin, 0).with_seat(0);
    let armed = gx_alloc::check::arm();
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.history[2][1], 0, "cleared");
    let r = EmitDerived::regions(&mut *d);
    assert_ne!(r.dirty_seat(2) & facet::TALLY, 0, "seat 2 was cleared");
    assert_eq!(r.dirty_seat(3) & facet::TALLY, 0, "seat 3 was not");
}
