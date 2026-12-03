//! #437: an undo mark's open, its savepoint line and its close replay. The
//! mark is canonical state (12 "The blob"), and while a savepoint is open a
//! frame write is journalled below the higher of the mark's `used` and the
//! savepoint's line (03 "Savepoints"), so a record whose rows sit under a mark
//! must replay to a store holding the same mark and the same line.

gx_alloc::install!();

use gx_log::replay::{Record, verify};
use gx_state::event::emit::{
    NO_BODY, close_mark_logged, commit_guard, frame_set, guard, open_mark_logged,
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
