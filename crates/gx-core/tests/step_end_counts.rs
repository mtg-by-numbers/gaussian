//! step-end-counts: the store header's live-duration counts gate the step
//! end (06 "Durations"; D-P3, #392). A plain check (CR 611.2b) runs the
//! watch only while a watched record is live; a named point (514.2, 511.3,
//! a step or a turn beginning) runs it while any record is live; with no
//! live record nothing runs at any point. The probe is a record the watch
//! would end: with its count hidden from the header, a gated point leaves
//! it live, so the watch did not run.

gx_alloc::install!();

mod step_end_support;
use gx_state::event::emit::dur;
use gx_view::ce::Point;
use step_end_support::{PLAIN_R, W};

const POINTS: [Point; 5] = [
    Point::Check,
    Point::StepBegins(3),
    Point::TurnBegins(0),
    Point::EndOfCombat(0),
    Point::Cleanup(1),
];

/// CR 400.7, 611.2a: with only watched records live, a step beginning
/// still runs the watch: an indefinite record scoped to a departed object
/// ends there.
#[test]
fn watched_records_alone_still_end_as_a_step_begins() {
    let (mut w, d) = W::new();
    let a = w.put(d.seat);
    w.add(0, a, PLAIN_R, d.seat, dur::INDEFINITE);
    w.add(1, a, PLAIN_R, d.seat, dur::WHILE_ON_BATTLEFIELD);
    assert_eq!((w.g.header.ce_clock, w.g.header.ce_watch), (0, 2));
    w.destroy(a);
    assert!(!w.end(Point::StepBegins(3)));
    assert!(!w.live(0) && !w.live(1), "both end: their object left");
    assert_eq!((w.g.header.ce_clock, w.g.header.ce_watch), (0, 0));
}

/// With only clock records counted, a plain check runs nothing (the
/// record the watch would end stays) and a named point runs the watch.
#[test]
fn clock_records_alone_skip_the_check() {
    let (mut w, d) = W::new();
    let a = w.put(d.seat);
    w.add(0, a, PLAIN_R, d.seat, dur::INDEFINITE);
    w.add(1, a, PLAIN_R, d.seat, dur::END_OF_TURN);
    w.destroy(a);
    // The probe: hide the watched record from the counts.
    w.g.header.ce_watch = 0;
    let armed = gx_alloc::check::arm();
    assert!(!w.end(Point::Check));
    assert_eq!(armed.disarm(), 0);
    assert!(w.live(0), "a check with no watched record runs no watch");
    w.g.header.ce_watch = 1;
    assert!(!w.end(Point::Check));
    assert!(!w.live(0), "counted, it ends at the check");
    assert!(w.live(1), "until end of turn stays");
}

/// With no record counted nothing runs at any point.
#[test]
fn no_counted_record_runs_nothing_anywhere() {
    let (mut w, d) = W::new();
    let a = w.put(d.seat);
    w.add(0, a, PLAIN_R, d.seat, dur::INDEFINITE);
    w.add(1, a, PLAIN_R, d.seat, dur::END_OF_TURN);
    w.destroy(a);
    w.g.header.ce_clock = 0;
    w.g.header.ce_watch = 0;
    for at in POINTS {
        assert!(!w.end(at));
        assert!(w.live(0) && w.live(1), "{at:?}: nothing ran");
    }
}
