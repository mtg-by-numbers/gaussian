//! Replay of rows whose state lives beside the ring (review F1): a
//! `FramePush` body and the header's `batch_next` that `emit_batch` advances
//! (docs/hld/03-events-journal.md "Event batches", "Invariants and verify";
//! docs/hld/12-state-blob.md "Replication").

gx_alloc::install!();

use gx_alloc::check;
use gx_log::log::SCOPE;
use gx_log::replay::{Record, ReplayError, replay, verify};
use gx_state::event::emit::NO_BODY;
use gx_state::event::{Event, EventKind, emit, emit_batch, next_batch};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Pos};

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn big(f: fn()) {
    let _s = serial();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

/// A frame push of `kind` with `body` words at payload offset 0 (16 B: the
/// 8 B header and four words).
fn push(batch: u16, kind: u32, body: bool) -> Event {
    let size_units = 2u32;
    Event::new(EventKind::FramePush, batch)
        .with_a(if body { 0 } else { NO_BODY })
        .with_b(7)
        .with_c(kind | (size_units << 8))
}

/// A `FramePush` whose body comes from the payload replays to the same frame
/// bytes: the body travels in the record (F1, 03 "Data").
#[test]
fn frame_push_body_replays() {
    big(frame_push_body_replays_body);
}

fn frame_push_body_replays_body() {
    let mut live = n4::Store::EMPTY;
    let mut d = Box::new(n4::Derived::ZERO);
    let armed = check::arm();
    let mut rec = Record::new(live);
    let body = [0x1111u16, 0x2222, 0x3333, 0x4444];
    for (k, with) in [(1u32, true), (2, false), (3, true)] {
        let id = next_batch(&mut live).unwrap();
        let ev = push(id, k, with);
        emit::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &ev, &body).unwrap();
        rec.record_with(&ev, &body).unwrap();
    }
    assert_eq!(rec.bodies().len(), 8);
    let before = check::counters(SCOPE);
    let r = verify(&rec, &live).expect("replay");
    assert_eq!(check::counters(SCOPE), before);
    assert_eq!(r.events, 3);
    assert_eq!(r.hash, rec.log.hash());

    // A record missing the body words is refused, not folded short.
    let mut short = Record::new(n4::Store::EMPTY);
    short.record(&push(0, 1, true));
    assert_eq!(
        replay(&short).err(),
        Some(ReplayError::BodiesLeft { words: 0 })
    );
    drop((rec, short));
    assert_eq!(armed.disarm(), 0);
}

/// `emit_batch` takes its id from `batch_next`; replay takes the same ids, so
/// the final store, `batch_next` included, verifies (F1).
#[test]
fn emit_batch_replays() {
    big(emit_batch_replays_body);
}

fn emit_batch_replays_body() {
    let mut live = n4::Store::EMPTY;
    for i in 0..6u16 {
        live.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .unwrap();
    }
    let mut d = Box::new(n4::Derived::ZERO);
    let armed = check::arm();
    let mut rec = Record::new(live);
    for _ in 0..2 {
        let lib = live.zone_slots(zone::library(0));
        let (a, b) = (lib[0], lib[1]);
        let mut rows = [
            Event::draw(0, 0, live.obj(a).unwrap().to_u32()),
            Event::draw(0, 0, live.obj(b).unwrap().to_u32()),
        ];
        emit_batch::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &mut rows, &[], &mut [])
            .unwrap();
        for r in &rows {
            rec.record(r);
        }
    }
    assert_eq!(live.header.batch_next, 2);
    let r = verify(&rec, &live).expect("replay");
    assert_eq!(r.events, 4);
    assert_eq!(r.store.header.batch_next, 2);
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}
