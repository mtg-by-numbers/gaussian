//! Saga lore counters and chapter abilities (CR 715.2b, 715.3a, 715.3c,
//! 703.4f, 122.6). Every engine call runs armed with zero allocations.

gx_alloc::install!();

mod saga_support;

use gx_core::act::ActError;
use gx_core::trigger::TrigError;
use saga_support::*;

/// CR 715.3a, 122.6: a Saga enters with one lore counter, put on it as it
/// enters, so chapter I triggers (and II and III do not).
#[test]
fn entering_with_one_lore_counter_pends_chapter_one() {
    let mut w = W::new(1);
    let me = w.active();
    let saga = w.create_in(THREE, me, gx_state::zone::hand(usize::from(me)));
    let armed = gx_alloc::check::arm();
    w.act_events(&[enter_row(saga)]);
    assert_eq!(armed.disarm(), 0);
    assert!(w.on_battlefield(saga));
    assert_eq!(w.lore(saga), 1);
    assert_eq!(w.pending_routines(), vec![CH1]);
}

/// CR 715.2b: chapter I resolves from the stack (the first priority).
#[test]
fn chapter_one_resolves_after_entering() {
    let mut w = W::new(2);
    let me = w.active();
    let saga = w.create_in(THREE, me, gx_state::zone::hand(usize::from(me)));
    w.act_events(&[enter_row(saga)]);
    let o = w.step();
    let gx_core::control::Outcome::Decision(d) = w.until(o, |w, d| {
        d.kind == gx_core::control::DecisionKind::Priority && w.stack_len() == 1
    }) else {
        panic!("expected priority with chapter I on the stack");
    };
    let before = w.life(me);
    let _ = w.resolve_all(&d);
    assert_eq!(w.life(me), before + 1, "chapter I gains 1");
    assert!(w.on_battlefield(saga), "lore 1 of 3 stays (CR 704.5s)");
}

/// CR 715.3c, 703.4f: the active seat's precombat main phase puts one lore
/// counter on each of its Sagas, and on no other seat's; chapter II follows.
#[test]
fn precombat_main_adds_lore_to_the_active_seats_sagas_only() {
    let mut w = W::new(3);
    let me = w.active();
    let other = (me + 1) % 4;
    let mine = w.create_bf(THREE, me);
    let theirs = w.create_bf(THREE, other);
    w.quiet_lore(mine, 1);
    w.quiet_lore(theirs, 1);
    let armed = gx_alloc::check::arm();
    let d = w.to_step(3);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.lore(mine), 2, "703.4f: one counter on mine");
    assert_eq!(w.lore(theirs), 1, "none on another seat's Saga");
    assert_eq!(w.stack_len(), 1, "chapter II is on the stack (715.2b)");
    let before = w.life(me);
    let _ = w.resolve_all(&d);
    assert_eq!(w.life(me), before + 2);
}

/// CR 715.3c, 715.2d: a Saga that lost all abilities has no chapter ability,
/// so the turn-based action skips it.
#[test]
fn a_saga_that_lost_all_abilities_gets_no_lore() {
    let mut w = W::new(4);
    let me = w.active();
    let blank = w.create_bf(THREE, me);
    w.quiet_lore(blank, 1);
    w.lose_all_abilities(me, blank);
    let _ = w.to_step(3);
    assert_eq!(w.lore(blank), 1);
    assert_eq!(w.stack_len(), 0);
}

/// CR 715.2d: a Saga with no chapter ability gets no lore counter.
#[test]
fn a_saga_without_chapters_gets_no_lore() {
    let mut w = W::new(5);
    let me = w.active();
    let bare = w.create_bf(BARE, me);
    let _ = w.to_step(3);
    assert_eq!(w.lore(bare), 0);
}

/// CR 715.2b: two counters in one row cross II and III together.
#[test]
fn two_counters_in_one_row_pend_two_chapters() {
    let mut w = W::new(6);
    let me = w.active();
    let saga = w.create_bf(THREE, me);
    w.quiet_lore(saga, 1);
    w.act_events(&[lore_row(saga, 2)]);
    assert_eq!(w.lore(saga), 3);
    assert_eq!(w.pending_routines(), vec![CH2, CH3]);
}

/// CR 715.2b: a chapter whose number the count did not newly reach does not
/// trigger (lore 2 to 3 pends III only; lore 0 to 1 pends I only).
#[test]
fn only_the_chapters_crossed_pend() {
    let mut w = W::new(7);
    let me = w.active();
    let saga = w.create_bf(THREE, me);
    w.quiet_lore(saga, 2);
    w.act_events(&[lore_row(saga, 1)]);
    assert_eq!(w.pending_routines(), vec![CH3]);
}

/// CR 715.2b: a lore counter removed and added again crosses the number
/// again, so the chapter pends again.
#[test]
fn a_removed_then_readded_counter_pends_the_chapter_again() {
    let mut w = W::new(8);
    let me = w.active();
    let saga = w.create_bf(THREE, me);
    w.quiet_lore(saga, 1);
    w.act_events(&[lore_row(saga, 1)]);
    assert_eq!(w.pending_routines(), vec![CH2]);
    w.act_events(&[unlore_row(saga, 1)]);
    assert_eq!(w.pending_routines(), vec![CH2], "removing pends nothing");
    w.act_events(&[lore_row(saga, 1)]);
    assert_eq!(w.pending_routines(), vec![CH2, CH2]);
}

/// CR 715.2b "onto this Saga": counters on another Saga do not pend this
/// one's chapter.
#[test]
fn counters_on_another_saga_pend_only_that_sagas_chapter() {
    let mut w = W::new(9);
    let me = w.active();
    let a = w.create_bf(THREE, me);
    let b = w.create_bf(FOUR, me);
    w.act_events(&[lore_row(b, 1)]);
    let src: Vec<u32> = w.pending().iter().map(|p| p.0).collect();
    assert_eq!(src, vec![b.to_u32()]);
    assert_eq!(w.pending_routines(), vec![FCH1]);
    assert_eq!(w.lore(a), 0);
}

/// CR 715.2b, 122.1: another counter kind on the Saga is not lore.
#[test]
fn other_counter_kinds_pend_nothing() {
    let mut w = W::new(10);
    let me = w.active();
    let saga = w.create_bf(THREE, me);
    w.act_events(&[
        gx_state::event::Event::new(gx_state::event::EventKind::AddCounters, 0)
            .with_a(saga.to_u32())
            .with_c(u32::from(gx_view::sba_cand::counter::PAGE) | 2 << 8),
    ]);
    assert!(w.pending().is_empty());
}

/// CR 715.2b: two lore rows naming one object in one batch are a capacity
/// stall (the before count cannot be told), never a chapter fired twice.
#[test]
fn two_lore_rows_naming_one_object_stall() {
    let mut w = W::new(11);
    let me = w.active();
    let saga = w.create_bf(THREE, me);
    let r = w.try_act(&[lore_row(saga, 1), lore_row(saga, 1)]);
    assert!(matches!(r, Err(ActError::Trigger(TrigError::Full))));
    assert_eq!(w.lore(saga), 0, "nothing was written");
    assert!(w.pending().is_empty());
    // One row each on two Sagas is fine.
    let other = w.create_bf(FOUR, me);
    w.act_events(&[lore_row(saga, 1), lore_row(other, 1)]);
    assert_eq!(w.pending_routines(), vec![CH1, FCH1]);
}
