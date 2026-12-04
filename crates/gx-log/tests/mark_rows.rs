//! #437: an undo mark's open, its savepoint line and its close replay. The
//! mark is canonical state (12 "The blob"), and while a savepoint is open a
//! frame write is journalled below the higher of the mark's `used` and the
//! savepoint's line (03 "Savepoints"), so a record whose rows sit under a mark
//! must replay to a store holding the same mark and the same line.

gx_alloc::install!();

use gx_log::replay::{Record, verify};
use gx_state::event::emit::{
    Guard, NO_BODY, close_mark_logged, commit_guard, frame_set, guard, open_mark_logged,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch, rollback};
use gx_state::journal::Full;
use gx_state::store::n4;

type St = n4::Store;

fn start() -> St {
    St::EMPTY
}

/// The issue's reproduction: a mark opened under `Full`, one `GainLife`
/// emitted into the record, then verify. Before #437 the record held no row
/// for the mark, so the replay had none and the store compare failed.
#[test]
fn a_row_under_an_open_mark_replays() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    let h = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    let b = next_batch(&mut *live).unwrap();
    let gain = Event::gain_life(b, 0, 3, 0);
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &gain, &[]).unwrap();
    assert_eq!(live.regions().mb.open_marks(), 1);
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert_eq!(r, Ok(2), "a decision posed mid-cast replays");
    // The close logs a row too: the record replays with no mark open.
    close_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec, h).unwrap();
    assert_eq!(live.regions().mb.open_marks(), 0);
    assert_eq!(live.regions().mb.head(), 0, "the close dropped the records");
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert_eq!(r, Ok(3), "a committed cast replays");
}

/// CR 734.1: a rollback to the mark drops the `MarkOpen` row with the mark,
/// so the shortened log still replays.
#[test]
fn a_rollback_to_the_mark_drops_its_row() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    let h = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    let b = next_batch(&mut *live).unwrap();
    let gain = Event::gain_life(b, 0, 3, 0);
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &gain, &[]).unwrap();
    assert_eq!(rec.log.len(), 2, "the open and the row");
    rollback::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, h, &mut [], &[]).unwrap();
    assert_eq!(rec.log.len(), 0, "the mark's rows went with it");
    assert_eq!(live.regions().mb.open_marks(), 0);
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert_eq!(r, Ok(0), "the shortened record replays");
}

/// A record started from a store taken mid-cast holds the open mark in its
/// start (12 "The blob"): the close then finds it and the record replays.
#[test]
fn a_record_from_a_mid_cast_store_replays_its_close() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut opened = Box::new(Record::new(*live));
    let h = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut opened).unwrap();
    // The blob: the store with the mark open, its records and its `Full` mark.
    let mut rec = Box::new(Record::new(*live));
    let b = next_batch(&mut *live).unwrap();
    let gain = Event::gain_life(b, 0, 2, 0);
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &gain, &[]).unwrap();
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(r.is_ok(), "a record from a blob mid-cast replays: {r:?}");
    close_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec, h).unwrap();
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(r.is_ok(), "its close replays: {r:?}");
}

/// 03 "Savepoints": a frame write saves the prior bytes below the higher of
/// the mark's `used` and the open savepoint's line. Here the frame sits above
/// the mark's `used`, so only the line makes the write journalled: a replay
/// that dropped the `SaveLine` row would journal nothing and hold a different
/// mark buffer. This is the row that failed the real game at decision 198.
#[test]
fn a_savepoint_line_under_a_mark_replays() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    // The mark opens at `used` 0; the frame is pushed above it.
    open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    let size = 40u32;
    let push = Event::new(K::FramePush, 0)
        .with_a(NO_BODY)
        .with_b(0)
        .with_c(1 | (size / 8) << 8);
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &push, &[]).unwrap();
    assert_eq!(live.regions().control.used, size as u16);
    // Only the mark's own `Full` record is in the buffer: the frame bytes lie
    // above the mark's `used`, so the push saved none of them.
    let after_open = live.regions().mb.head();
    assert_eq!(after_open, 24, "the `Full` mark record and no more");
    // A guard's savepoint puts the line at the frame's end; a write into the
    // frame is journalled because of it.
    let g = guard::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    assert_eq!(live.regions().mb.save_used(), size as usize);
    let set = Event::new(K::FrameSet, 0).with_c(frame_set(16, 4));
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &set, &[]).unwrap();
    commit_guard::<Full, Record<St>, St>(&mut live, &mut rec, g).unwrap();
    assert_eq!(live.regions().mb.save_used(), 0, "the release put it back");
    assert!(
        live.regions().mb.head() > after_open,
        "the write was journalled"
    );
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(r.is_ok(), "the savepoint line replays: {r:?}");
}

/// #1428 item 24: a batch's own mark is closed through [`commit_guard`],
/// which ran the unlogged `close_mark`: the record held the `MarkOpen` row
/// and no `MarkClose` one, so the replay ended with the mark open.
#[test]
fn commit_guard_mark_logs_mark_close_and_replays_bit_for_bit() {
    let mut live = Box::new(start());
    let mut rec = Box::new(Record::new(*live));
    let h = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    commit_guard::<Full, Record<St>, St>(&mut live, &mut rec, Guard::Mark(h)).unwrap();
    assert_eq!(live.regions().mb.open_marks(), 0);
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert_eq!(r, Ok(2), "the guard's own mark closed and replays");
}

/// #1428 item 25: closing the outermost mark while a guard's savepoint is
/// still open left the savepoint line in the live buffer after the release
/// put it back, and the close never cleared it replay-side: a replay kept the
/// stale line, so a later write below it journalled records no live game
/// wrote.
#[test]
fn close_mark_before_commit_guard_clears_save_used_and_replays_bit_for_bit() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    let size = 40u32;
    let push = Event::new(K::FramePush, 0)
        .with_a(NO_BODY)
        .with_b(0)
        .with_c(1 | (size / 8) << 8);
    // (1) the mark opens at `used` 0, (2) the frame is pushed above it.
    let h = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &push, &[]).unwrap();
    // (3) the guard's savepoint puts the line at the frame's end.
    let g = guard::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    assert_eq!(live.regions().mb.save_used(), size as usize);
    // (4) the mark closes, then (5) the guard is committed: the release puts
    // the line back to zero with no row for it.
    close_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec, h).unwrap();
    assert_eq!(live.regions().mb.open_marks(), 0);
    commit_guard::<Full, Record<St>, St>(&mut live, &mut rec, g).unwrap();
    assert_eq!(live.regions().mb.save_used(), 0, "the release put it back");
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(r.is_ok(), "the closed mark cleared the line too: {r:?}");
    // A second mark opens on a shorter stack: a push above it is journalled
    // by neither, while a stale replay line would journal it.
    let pop = Event::new(K::FramePop, 0);
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &pop, &[]).unwrap();
    assert_eq!(live.regions().control.used, 0, "the frame popped");
    let h2 = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &push, &[]).unwrap();
    close_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec, h2).unwrap();
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(r.is_ok(), "no spurious undo record replays: {r:?}");
}

/// #1456 item 7: nested savepoints committed after the outermost mark closes
/// must not resurrect a non-zero `save_used` without logging `SaveLine`.
#[test]
fn nested_guards_commit_after_close_mark_matches_full_replay() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    let size = 40u32;
    let push = Event::new(K::FramePush, 0)
        .with_a(NO_BODY)
        .with_b(0)
        .with_c(1 | (size / 8) << 8);

    let h = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &push, &[]).unwrap();
    assert_eq!(live.regions().control.used, 40);
    let g1 = guard::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    assert_eq!(live.regions().mb.save_used(), 40);
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &push, &[]).unwrap();
    assert_eq!(live.regions().control.used, 80);
    let g2 = guard::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    assert_eq!(live.regions().mb.save_used(), 80);

    close_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec, h).unwrap();
    commit_guard::<Full, Record<St>, St>(&mut live, &mut rec, g2).unwrap();
    assert_eq!(
        live.regions().mb.save_used(),
        0,
        "committing inner guard after outermost close must not resurrect save_used"
    );
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(
        r.is_ok(),
        "inner guard commit after close must match Full replay: {r:?}"
    );
    commit_guard::<Full, Record<St>, St>(&mut live, &mut rec, g1).unwrap();

    assert_eq!(
        live.regions().mb.save_used(),
        0,
        "committing outer guard after outermost close must leave save_used == 0"
    );
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(r.is_ok(), "nested guards after close must replay: {r:?}");
}

/// #1456 item 8: rolling back the outermost mark after a guard raised
/// `SAVE_USED_AT` must zero `save_used` so live and `Full` replay agree.
#[test]
fn rollback_outer_mark_after_guard_matches_full_replay() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    let size = 40u32;
    let push = Event::new(K::FramePush, 0)
        .with_a(NO_BODY)
        .with_b(0)
        .with_c(1 | (size / 8) << 8);

    let h0 = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &push, &[]).unwrap();
    let _g = guard::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    assert_eq!(live.regions().mb.save_used(), 40);

    rollback::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, h0, &mut [], &[]).unwrap();
    assert_eq!(
        live.regions().mb.save_used(),
        0,
        "rolling back outer mark must clear save_used"
    );
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(
        r.is_ok(),
        "rollback of outer mark after guard must replay: {r:?}"
    );
}

/// #1456 item 8: rolling back an inner nested mark after an inner guard must
/// restore the outer savepoint's `save_used` so live and `Full` replay agree.
#[test]
fn rollback_inner_mark_restores_outer_save_used_and_matches_full_replay() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    let size = 40u32;
    let push = Event::new(K::FramePush, 0)
        .with_a(NO_BODY)
        .with_b(0)
        .with_c(1 | (size / 8) << 8);

    let _h0 = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &push, &[]).unwrap();
    let used1 = live.regions().control.used as usize;
    assert_eq!(used1, 40);
    let _g0 = guard::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    assert_eq!(live.regions().mb.save_used(), used1);

    let h1 = open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &push, &[]).unwrap();
    let used2 = live.regions().control.used as usize;
    assert_eq!(used2, 80);
    let _g1 = guard::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    assert_eq!(live.regions().mb.save_used(), used2);

    rollback::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, h1, &mut [], &[]).unwrap();
    assert_eq!(
        live.regions().mb.save_used(),
        used1,
        "rolling back inner mark must restore outer save_used"
    );
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(
        r.is_ok(),
        "rollback of inner mark across inner guard must replay: {r:?}"
    );
}

/// #1458 item 25: reclaiming dead engine-mark rows past the 160-row `links`
/// pool under `Full` replays to a byte-equal store.
#[test]
fn link_set_reclaim_dead_mark_matches_full_replay() {
    use gx_state::zone::{self, Cause, Pos, pack_dest};

    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));

    let b = next_batch(&mut *live).unwrap();
    let mut obj = emit::<Full, Record<St>, St>(
        &mut live,
        &mut d,
        &mut rec,
        &Event::zone_move(
            b,
            1,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(10),
        &[],
    )
    .unwrap();

    for i in 0..170u32 {
        let b = next_batch(&mut *live).unwrap();
        let ev = Event::new(K::LinkSet, b)
            .with_a(obj.to_u32())
            .with_b(0x7F46 | ((i + 1) << 16));
        emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &ev, &[]).unwrap();
        let b = next_batch(&mut *live).unwrap();
        let exiled = emit::<Full, Record<St>, St>(
            &mut live,
            &mut d,
            &mut rec,
            &Event::zone_move(
                b,
                obj.to_u32(),
                pack_dest(zone::exile(n4::N), Pos::Bottom),
                Cause::Exile,
            ),
            &[],
        )
        .unwrap();
        let b = next_batch(&mut *live).unwrap();
        obj = emit::<Full, Record<St>, St>(
            &mut live,
            &mut d,
            &mut rec,
            &Event::zone_move(
                b,
                exiled.to_u32(),
                pack_dest(zone::battlefield(n4::N), Pos::Bottom),
                Cause::Exile,
            ),
            &[],
        )
        .unwrap();
    }

    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert!(r.is_ok(), "reclaimed LinkSet rows must replay: {r:?}");
}

/// #1639: after a checkpoint the log's tail continues, so a `Full` mark opened
/// then holds `ring_tail = base_tail + index`; a replay must rebuild the same
/// tail and verify against the live store.
#[test]
fn a_mark_opened_after_a_checkpoint_replays_with_the_continued_tail() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    for _ in 0..5 {
        let b = next_batch(&mut *live).unwrap();
        let gain = Event::gain_life(b, 0, 1, 0);
        emit::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, &gain, &[]).unwrap();
    }
    rec.checkpoint().unwrap();
    assert_eq!(rec.log.len(), 5);
    open_mark_logged::<Full, Record<St>, St>(&mut live, &mut rec).unwrap();
    let r = verify(&rec, &*live)
        .map(|r| r.events)
        .map_err(|e| format!("{e:?}"));
    assert_eq!(r, Ok(1), "the mark's tail continues from the checkpoint");
}
