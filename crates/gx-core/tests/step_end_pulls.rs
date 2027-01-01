//! step-end-pulls: a step end with live `ce` records pulls the `chars`
//! view only when one of them reads it, the layer-2 controller of "for as
//! long as you control" (CR 611.2b, 514.2; D12; #392). Every other
//! duration reads the record and the store alone, so a stale `chars`
//! stays stale through the watch. Design: docs/hld/06-layers.md
//! "Durations".

gx_alloc::install!();

mod step_end_support;
use gx_state::event::emit::dur;
use gx_view::ce::Point;
use step_end_support::{PLAIN_R, SEIZE_R, W};

/// CR 514.2, 611.2b (#392): with one live "until end of turn" record and no
/// "for as long as you control" record, a step begins without pulling
/// `chars` (the record does not end there), and the cleanup ends it.
#[test]
fn a_step_end_with_no_controlled_record_reads_no_chars() {
    let (mut w, d) = W::new();
    let a = w.put(d.seat);
    w.add(0, a, PLAIN_R, d.seat, dur::END_OF_TURN);
    w.refresh();
    w.put(d.seat);
    assert!(!w.chars_fresh(), "a new creature leaves chars stale");
    let armed = gx_alloc::check::arm();
    assert!(!w.end(Point::StepBegins(3)));
    assert_eq!(armed.disarm(), 0);
    assert!(w.live(0), "until end of turn does not end as a step begins");
    assert!(!w.chars_fresh(), "the step end did not pull chars");
    assert!(!w.end(Point::Check));
    assert!(!w.chars_fresh(), "nor did the check");
    assert!(!w.end(Point::Cleanup(1)));
    assert!(!w.live(0), "the cleanup ends it (514.2)");
}

/// CR 611.2b, 613.1b (D12): a live "for as long as you control" record
/// makes the step end pull `chars`, and it ends at the check once a layer-2
/// effect gives the creature to another seat, which only a current `chars`
/// shows (the store's controller is unchanged). With the pull skipped the
/// watch reads the stale controller and the record stays.
#[test]
fn a_controlled_record_pulls_chars_and_ends_when_control_changes() {
    let (mut w, d) = W::new();
    let s = d.seat;
    let other = (s + 1) % 4;
    let a = w.put(s);
    w.add(0, a, PLAIN_R, s, dur::WHILE_CONTROLLED);
    w.add(1, a, PLAIN_R, s, dur::END_OF_TURN);
    assert!(!w.end(Point::Check));
    assert!(w.live(0), "still controlled");
    assert!(w.chars_fresh(), "the record reads chars, so it was pulled");
    w.add(2, a, SEIZE_R, other, dur::INDEFINITE);
    assert!(!w.chars_fresh(), "the control effect leaves chars stale");
    assert_eq!(w.g.slots[a.slot as usize].controller(), s);
    assert!(!w.end(Point::Check));
    assert!(!w.live(0), "control changed: the record ends (611.2b)");
    assert!(w.live(1), "until end of turn stays");
    assert!(w.live(2), "the control effect stays");
}
