//! CR 611.3a, 604.7, 400.7: a condition decided at the build (`SOURCE_UNTAPPED`)
//! that is false leaves its source with no entry, yet `ce` records its code. A
//! slot dirty beside it is loud only when it is, or was, such a source: the one
//! that left, turned, changed hands or was replaced is found by what the last
//! `chars` build held of it, and a permanent that enters (it was nowhere) or
//! moves between library, hand and stack is not. Each test ends with a
//! comparison against a refresh from zero.

use super::walk::same;
use super::*;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::store::d06_layers::CeRecord;
use gx_view::ce::part::copy_val;

/// A refresh from zero holds what the pulled views hold.
fn zero(w: &mut World, what: &str) {
    let _ = w.pt(0);
    let mut full = Box::new(Dv::ZERO);
    derive::pull(&*w.g, &mut *full, &Prog::default(), &mut *w.w, ViewId::Chars).expect("full");
    assert!(same(&w.d, &full), "{what}");
}

/// The board of [`sentry_board`] with the source in slot 0 tapped: its
/// condition is false, so it has no entry and `ce` still records the code.
fn tapped_gate(card: u16) -> World {
    let mut w = sentry_board(card);
    w.turn(0, EventKind::Tap);
    assert!(w.rebuilds(), "the source taps");
    assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)));
    zero(&mut w, "tapped");
    w
}

/// After the source is gone no code is recorded: a permanent entering or
/// leaving is no reason to rebuild.
fn is_quiet_again(w: &mut World, what: &str) {
    w.create(2, 3, TAPPER);
    assert!(!w.rebuilds(), "{what}: a creature enters");
    w.leave(3);
    assert!(!w.rebuilds(), "{what}: it leaves");
    zero(w, what);
}

/// A source whose condition is false has no entry to be found by; it leaves
/// and the recorded code must go.
#[test]
fn a_source_with_a_false_condition_leaves() {
    let mut w = tapped_gate(SENTRY);
    w.leave(0);
    assert!(w.rebuilds(), "the source left");
    zero(&mut w, "left");
    is_quiet_again(&mut w, "left");
}

/// The source's other face has no gate: it transforms away from the one that
/// had it (CR 712.6d) and the code goes.
#[test]
fn a_source_whose_gate_face_goes_down_leaves_no_code() {
    let mut w = sentry_board(TURNCOAT);
    w.transform(0);
    assert_eq!(w.pt(0), (3, 3), "the gate face is up");
    w.turn(0, EventKind::Tap);
    assert!(w.rebuilds());
    zero(&mut w, "tapped");
    w.transform(0);
    assert!(w.rebuilds(), "the face with no gate comes up");
    zero(&mut w, "transformed");
    is_quiet_again(&mut w, "transformed");
}

/// A tapped source turns face down (CR 708.2), is phased out (CR 702.26b) or
/// changes controller (CR 613.1b): each is a rebuild, and ends equal to zero.
#[test]
fn a_tapped_source_that_turns_phases_or_changes_hands() {
    for kind in [
        EventKind::TurnFaceDown,
        EventKind::PhaseOut,
        EventKind::ControlChange,
    ] {
        let mut w = tapped_gate(SENTRY);
        let o = w.obj(0);
        w.em(Event::new(kind, 0).with_a(o).with_seat(2));
        assert!(w.rebuilds(), "{kind:?}");
        zero(&mut w, &format!("{kind:?}"));
        // Back again: face up, phased in, home.
        let back = match kind {
            EventKind::TurnFaceDown => EventKind::TurnFaceUp,
            EventKind::PhaseOut => EventKind::PhaseIn,
            _ => EventKind::ControlChange,
        };
        w.em(Event::new(back, 0).with_a(o).with_seat(0));
        let _ = w.rebuilds();
        zero(&mut w, &format!("{kind:?} undone"));
    }
}

/// CR 400.7: between two pulls the slot's object ceases to exist and another
/// takes the slot; the new one is no source, and the old code goes.
#[test]
fn a_slot_is_reused_by_another_object() {
    let mut w = tapped_gate(SENTRY);
    let o = w.obj(0);
    w.em(Event::zone_move(0, o, pack_dest(zone::NONE, Pos::Top), Cause::Cease));
    w.create(1, 0, BYSTANDER);
    assert!(w.rebuilds(), "another object took the source's slot");
    zero(&mut w, "reused");
    assert_eq!(w.entries(), 0);
    is_quiet_again(&mut w, "reused");
}

/// A permanent that was never a source and enters or leaves beside the tapped
/// source's code is quiet; one that was on the battlefield may have been, and
/// is not (the committed entry's card is not looked up).
#[test]
fn only_a_slot_that_stood_on_the_battlefield_is_loud() {
    let mut w = tapped_gate(SENTRY);
    w.create(1, 3, TAPPER);
    assert!(!w.rebuilds(), "a creature enters");
    zero(&mut w, "entered");
    w.leave(3);
    assert!(w.rebuilds(), "one that stood on the battlefield leaves");
    zero(&mut w, "left");
}

/// A rollback over the source's leaving and its face turning.
#[test]
fn a_rollback_over_a_source_that_leaves() {
    for transform in [false, true] {
        let mut w = if transform {
            let mut w = sentry_board(TURNCOAT);
            w.transform(0);
            w.turn(0, EventKind::Tap);
            assert!(w.rebuilds());
            w
        } else {
            tapped_gate(SENTRY)
        };
        let h = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
        w.marked = true;
        if transform {
            w.transform(0);
        } else {
            w.leave(0);
        }
        assert!(w.rebuilds(), "{transform}: under the mark");
        zero(&mut w, "under the mark");
        w.marked = false;
        rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), h, &mut [], &[]).expect("rollback");
        let _ = w.rebuilds();
        zero(&mut w, "rolled back");
        assert_eq!((w.entries(), w.pt(0)), (0, (1, 1)), "{transform}");
        w.turn(0, EventKind::Untap);
        assert!(w.rebuilds(), "{transform}: the source untaps");
        assert_eq!(w.entries(), 1);
        zero(&mut w, "untapped");
    }
}

/// CR 707.2, 613.2a: a tapped source becomes a copy of a card with no gate: its
/// own static is gone, the code with it; when the copy ends the gate is back.
#[test]
fn a_tapped_source_that_becomes_a_copy() {
    let mut w = tapped_gate(SENTRY);
    let mut r = CeRecord {
        src: w.obj(0),
        scope: w.obj(0),
        routine: COPY,
        regs: copy_val::to_regs(copy_val::pack(BYSTANDER, 0, 0)),
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    r.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut words));
    w.em_with(Event::new(EventKind::CeAdd, 0).with_c(0), &words);
    assert!(w.rebuilds(), "the record came");
    zero(&mut w, "copy");
    is_quiet_again(&mut w, "copy");
    w.em_with(Event::new(EventKind::CeEnd, 0).with_c(0), &[]);
    assert!(w.rebuilds(), "the record went");
    zero(&mut w, "copy ended");
    w.turn(0, EventKind::Untap);
    assert!(w.rebuilds(), "the gate is back");
    assert_eq!(w.entries(), 1);
    zero(&mut w, "untapped");
}

/// A source enters, taps and leaves between pulls of `ce` alone: the `chars`
/// entry of its slot is older than the code `ce` recorded (zone byte 0). By
/// reading, that can only keep a code too long, never drop one: the slot has
/// the static now, so its leaving rebuilds.
#[test]
fn a_source_that_enters_and_leaves_between_two_pulls_of_ce() {
    let mut w = sentry_board(BYSTANDER);
    w.create(0, 3, SENTRY);
    w.turn(3, EventKind::Tap);
    assert!(w.rebuilds(), "the source entered");
    assert_eq!(w.entries(), 0);
    w.leave(3);
    assert!(w.rebuilds(), "the source left before chars saw it");
    zero(&mut w, "left");
    // The code went with it: a creature entering and leaving is quiet.
    w.create(2, 4, TAPPER);
    assert!(!w.rebuilds(), "a creature enters");
    w.leave(4);
    assert!(!w.rebuilds(), "it leaves");
    zero(&mut w, "quiet");
}
