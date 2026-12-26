//! The oracle's keyword-dependency shape (CR 613.8a, 613.8b): a board with a
//! keyword-reading layer-6 scope beside a keyword grant and removal pair, then
//! one-slot changes to each object in turn. After each, the incremental
//! `chars` equals a rebuild from zero.

#[path = "../chars_layer6_dependency/board.rs"]
mod board;

use board::*;
use gx_state::event::{Event, EventKind as K, SEAT_NONE, counter, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::Store as St;
use gx_view::chars::{self, kw};

fn kw_counter<J: gx_state::journal::Journal>(
    g: &mut St,
    d: &mut gx_state::store::n4::Derived,
    slot: usize,
    kind: K,
    bit: u64,
) {
    let x = g.obj(slot as u16).expect("live").to_u32();
    let cid = counter::KEYWORD_FROM + bit.trailing_zeros() as u8;
    let ev = Event::new(kind, 0)
        .with_seat(SEAT_NONE)
        .with_a(x)
        .with_c(u32::from(cid) | (1 << 8));
    em::<J>(g, d, ev);
}

#[test]
fn a_one_slot_change_on_a_keyword_dependency_board_equals_a_rebuild() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    for slot in 0..BOARD.len() {
        let (mut g, mut d) = board(&BOARD, &p, &mut w);
        add_counter(&mut g, &mut d, slot);
        pull_all(&g, &mut d, &p, &mut w);
        assert!(rebuilt_same(&g, &d, &p, &mut w), "counter on slot {slot}");

        // Keyword counter added, removed, and stamped again on each slot
        // (CR 122.1b, 613.7c, 613.8a).
        kw_counter::<NoJournal>(&mut g, &mut d, slot, K::AddCounters, kw::FLYING);
        pull_all(&g, &mut d, &p, &mut w);
        assert!(
            rebuilt_same(&g, &d, &p, &mut w),
            "flying counter added on slot {slot}"
        );
        kw_counter::<NoJournal>(&mut g, &mut d, slot, K::RemoveCounters, kw::FLYING);
        pull_all(&g, &mut d, &p, &mut w);
        assert!(
            rebuilt_same(&g, &d, &p, &mut w),
            "flying counter removed on slot {slot}"
        );
        kw_counter::<NoJournal>(&mut g, &mut d, slot, K::AddCounters, kw::FLYING);
        pull_all(&g, &mut d, &p, &mut w);
        assert!(
            rebuilt_same(&g, &d, &p, &mut w),
            "flying counter restamped on slot {slot}"
        );
    }
}

/// CR 122.1b, 613.7c, 613.8a: a board with only a keyword-reading static and a
/// creature (`ABILITY_REACHED == 0`, `KEYWORD_SCOPE` set) matches a rebuild
/// incrementally across adding, removing, and rolling back a flying counter.
#[test]
fn keyword_counter_dependency_matches_rebuild_and_rollback() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let (mut g, mut d) = board(&[CARD_LORD, CARD_BEAR], &p, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, 0);
    assert!(!chars::has(&entry(&d, 1), kw::FLYING | kw::INDESTRUCTIBLE));

    // Rollback of adding the flying counter restores the ground creature.
    let mark = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
    kw_counter::<Undo>(&mut g, &mut d, 1, K::AddCounters, kw::FLYING);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "after add");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).expect("rollback");
    pull_all(&g, &mut d, &p, &mut w);
    assert!(!chars::has(&entry(&d, 1), kw::FLYING));
    assert!(!chars::has(&entry(&d, 1), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "after add rollback");

    // Add, then rollback of removing restores flying and indestructible.
    kw_counter::<NoJournal>(&mut g, &mut d, 1, K::AddCounters, kw::FLYING);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::FLYING | kw::INDESTRUCTIBLE));
    let mark2 = open_mark::<Undo, (), St>(&mut g, &()).expect("mark2");
    kw_counter::<Undo>(&mut g, &mut d, 1, K::RemoveCounters, kw::FLYING);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(!chars::has(&entry(&d, 1), kw::FLYING));
    assert!(!chars::has(&entry(&d, 1), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "after remove");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark2, &mut [], &[]).expect("rollback2");
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "after remove rollback");
}
