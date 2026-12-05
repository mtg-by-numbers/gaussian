//! Read ahead (CR 702.155a-c, 715.3b): a Saga with it enters with a chosen
//! number of lore counters, and the turn it entered a chapter ability triggers
//! only on that exact count. Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

mod saga_support;

use gx_core::control::{Decision, DecisionKind, Outcome};
use saga_support::*;

/// Chapter III and IV of the four-chapter Saga's routines.
const FCH2: u16 = 312;
const FCH3: u16 = 313;

/// Enters `card` for `me` from hand and returns the entry choice posed to its
/// controller.
fn enter_asking(w: &mut W, card: u16, me: u8) -> (gx_state::store::ObjRef, Decision) {
    let saga = w.create_in(card, me, gx_state::zone::hand(usize::from(me)));
    w.act_events(&[enter_row(saga)]);
    assert!(!w.on_battlefield(saga), "the entry waits for the choice");
    assert_eq!(w.lore(saga), 0, "no counter before the answer (CR 614.12)");
    let Outcome::Decision(d) = w.step() else {
        panic!("expected the read-ahead choice");
    };
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, me));
    (saga, d)
}

/// The object `o` became when it entered (CR 400.7: a new incarnation).
fn entered(w: &W, o: gx_state::store::ObjRef) -> gx_state::store::ObjRef {
    gx_state::store::ObjRef {
        slot: o.slot,
        incarnation: w.g.slots[usize::from(o.slot)].incarnation,
    }
}

/// CR 702.155b: "as this Saga enters, its controller chooses a number from 1
/// to its final chapter number"; CR 702.155a: only chapter III triggers when
/// three lore counters are put on it as it enters.
#[test]
fn choosing_three_of_four_pends_only_chapter_three() {
    let mut w = W::started(21);
    let me = w.active();
    let (saga, d) = enter_asking(&mut w, AHEAD4, me);
    assert_eq!(d.count, 4, "chapters 1 to 4, never 0");
    let armed = gx_alloc::check::arm();
    let _ = w.apply(&d, 2);
    assert_eq!(armed.disarm(), 0);
    assert!(w.on_battlefield(saga));
    assert_eq!(w.lore(saga), 3, "chapter 3 is index 2");
    assert_eq!(w.pending_routines(), vec![FCH3], "I and II do not trigger");
}

/// CR 702.155a: a lore counter put on it later that turn makes the count
/// exactly 4, so chapter IV triggers.
#[test]
fn a_counter_later_that_turn_pends_the_next_chapter() {
    let mut w = W::started(22);
    let me = w.active();
    let (saga, d) = enter_asking(&mut w, AHEAD4, me);
    let _ = w.apply(&d, 2);
    let saga = entered(&w, saga);
    w.act_events(&[lore_row(saga, 1)]);
    assert_eq!(w.lore(saga), 4);
    assert_eq!(w.pending_routines(), vec![FCH3, FCH4]);
}

/// CR 702.155a: the turn it entered, two counters at once skip the chapter
/// between: only the one whose number is the exact count triggers.
#[test]
fn two_counters_at_once_that_turn_pend_only_the_exact_chapter() {
    let mut w = W::started(23);
    let me = w.active();
    let (saga, d) = enter_asking(&mut w, AHEAD4, me);
    let _ = w.apply(&d, 0);
    let saga = entered(&w, saga);
    assert_eq!(w.pending_routines(), vec![FCH1]);
    w.act_events(&[lore_row(saga, 2)]);
    assert_eq!(w.lore(saga), 3);
    assert_eq!(w.pending_routines(), vec![FCH1, FCH3], "II is skipped");
}

/// CR 702.155a: after the turn it entered the ordinary test applies again,
/// so two counters at once cross both chapters.
#[test]
fn a_later_turn_uses_the_ordinary_crossing_test() {
    let mut w = W::started(24);
    let me = w.active();
    let (saga, d) = enter_asking(&mut w, AHEAD4, me);
    let _ = w.apply(&d, 0);
    let saga = entered(&w, saga);
    let o = w.step();
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.active() != me && w.stack_len() == 0
    }) else {
        panic!("expected the next turn");
    };
    w.act_events(&[lore_row(saga, 2)]);
    assert_eq!(w.lore(saga), 3);
    assert_eq!(w.pending_routines(), vec![FCH2, FCH3]);
}

/// CR 702.155a: on its controller's next precombat main phase the turn-based
/// action puts a counter on a Saga that chose 2 of 3, and chapter III triggers.
#[test]
fn next_turns_precombat_counter_pends_chapter_three() {
    let mut w = W::started(25);
    let me = w.active();
    let (saga, d) = enter_asking(&mut w, AHEAD3, me);
    let _ = w.apply(&d, 1);
    assert_eq!(w.lore(saga), 2);
    assert_eq!(w.pending_routines(), vec![CH2]);
    let mut left = false;
    let o = w.step();
    let Outcome::Decision(_) = w.until(o, |w, d| {
        left |= w.active() != me;
        left && d.kind == DecisionKind::Priority && w.active() == me && w.g.turn_plan.cursor == 3
    }) else {
        panic!("expected the next precombat main");
    };
    assert_eq!(w.lore(saga), 3, "703.4f: one counter");
    assert_eq!(w.stack_len(), 1, "chapter III alone is on the stack");
}

/// CR 702.155c: a second instance changes nothing, and a Saga without read
/// ahead still enters with one counter and no choice (CR 715.3a).
#[test]
fn without_read_ahead_one_counter_and_no_choice() {
    let mut w = W::started(26);
    let me = w.active();
    let saga = w.create_in(FOUR, me, gx_state::zone::hand(usize::from(me)));
    w.act_events(&[enter_row(saga)]);
    assert!(w.on_battlefield(saga), "no choice is asked");
    assert_eq!(w.lore(saga), 1);
    assert_eq!(w.pending_routines(), vec![FCH1]);
}

/// CR 702.155b, 715.3b, 614.12, 614.1c: the Saga enters with the CHOSEN
/// number of lore counters, and a replacement that doubles counters put on a
/// permanent its controller controls modifies that number, so choosing 3 under
/// a doubler enters with 6, not 2 + 2. The turn it entered the exact-count test
/// reads 6, which names none of chapters I to IV.
#[test]
fn a_counter_doubler_doubles_the_chosen_number() {
    let mut w = W::started(27);
    let me = w.active();
    w.create_bf(gx_view::repl_index::stub::DOUBLE_COUNTERS, me);
    let (saga, d) = enter_asking(&mut w, AHEAD4, me);
    let _ = w.apply(&d, 2);
    assert!(w.on_battlefield(saga));
    assert_eq!(w.lore(saga), 6, "twice the chosen 3, not 2 + 2");
    assert!(w.pending_routines().is_empty(), "6 is no chapter's number");
}

/// CR 614.1c, 614.12: a Saga without read ahead enters under the same
/// doubler: its one lore counter is put on "a permanent you control" as it
/// enters, so it enters with two.
#[test]
fn a_counter_doubler_doubles_the_entry_lore_counter() {
    let mut w = W::started(28);
    let me = w.active();
    w.create_bf(gx_view::repl_index::stub::DOUBLE_COUNTERS, me);
    let saga = w.create_in(FOUR, me, gx_state::zone::hand(usize::from(me)));
    w.act_events(&[enter_row(saga)]);
    assert_eq!(w.lore(saga), 2);
}
