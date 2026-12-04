//! The Saga final-chapter state-based action (CR 715.4, 704.5s, 701.21a,
//! 715.2d). Every engine call runs armed with zero allocations.

gx_alloc::install!();

mod saga_support;

use gx_state::zone::{self, Cause};
use saga_support::*;

/// CR 704.5s: a Saga whose lore count reached its final chapter number,
/// with no chapter ability triggered, is sacrificed by its controller.
#[test]
fn final_chapter_with_nothing_pending_is_sacrificed() {
    let mut w = W::new(1);
    let me = w.active();
    let saga = w.create_bf(THREE, me);
    w.quiet_lore(saga, 3);
    let armed = gx_alloc::check::arm();
    let _ = w.play_to(2);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone_of(saga), zone::graveyard(usize::from(me)));
    assert!(w.moved_by(saga, Cause::Sacrifice), "701.21a: a sacrifice");
}

/// CR 704.5s: the final chapter pending, then on the stack, holds the Saga;
/// after it resolves the Saga is sacrificed.
#[test]
fn final_chapter_pending_or_on_the_stack_holds_the_saga() {
    let mut w = W::new(2);
    let me = w.active();
    let saga = w.create_bf(THREE, me);
    w.quiet_lore(saga, 2);
    w.act_events(&[lore_row(saga, 1)]);
    assert_eq!(w.pending_routines(), vec![CH3]);
    let o = w.step();
    let posed = w.until(o, |w, d| {
        d.kind == gx_core::control::DecisionKind::Priority && w.stack_len() == 1
    });
    let gx_core::control::Outcome::Decision(d) = posed else {
        panic!("expected priority with chapter III on the stack");
    };
    assert!(w.on_battlefield(saga), "held while chapter III is stacked");
    let before = w.life(me);
    let _ = w.resolve_all(&d);
    assert_eq!(w.life(me), before + 4, "chapter III resolved");
    assert_eq!(w.zone_of(saga), zone::graveyard(usize::from(me)));
    assert!(w.moved_by(saga, Cause::Sacrifice));
}

/// CR 704.5s: only a chapter ability holds the Saga; another triggered
/// ability of it on the stack does not.
#[test]
fn a_non_chapter_trigger_does_not_hold_the_saga() {
    let mut w = W::new(3);
    let me = w.active();
    let saga = w.create_bf(EXTRA, me);
    w.quiet_lore(saga, 3);
    w.act_events(&[gain_row(me, 1)]);
    assert_eq!(w.pending_routines(), vec![EXTRA_RT]);
    let _ = w.play_to(2);
    assert_eq!(w.zone_of(saga), zone::graveyard(usize::from(me)));
}

/// CR 715.2d, 704.5s: a four-chapter Saga with three counters stays.
#[test]
fn below_the_final_chapter_the_saga_stays() {
    let mut w = W::new(4);
    let me = w.active();
    let saga = w.create_bf(FOUR, me);
    w.quiet_lore(saga, 3);
    let _ = w.play_to(2);
    assert!(w.on_battlefield(saga));
    w.quiet_lore(saga, 1);
    let _ = w.play_to(3);
    assert_eq!(w.zone_of(saga), zone::graveyard(usize::from(me)));
}

/// CR 715.2d, 704.5s: a Saga with no chapter ability and lore counters stays.
#[test]
fn a_saga_without_chapters_stays_with_lore_counters() {
    let mut w = W::new(5);
    let me = w.active();
    let bare = w.create_bf(BARE, me);
    w.quiet_lore(bare, 5);
    let _ = w.play_to(2);
    assert!(w.on_battlefield(bare));
}

/// CR 715.2d, 613.1f: a Saga that lost all abilities has no final chapter
/// number, so it is not sacrificed.
#[test]
fn a_saga_that_lost_all_abilities_stays() {
    let mut w = W::new(6);
    let me = w.active();
    let saga = w.create_bf(THREE, me);
    w.quiet_lore(saga, 3);
    w.lose_all_abilities(me, saga);
    let _ = w.play_to(2);
    assert!(w.on_battlefield(saga));
}
