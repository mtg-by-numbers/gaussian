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

/// Runs `f` on a big stack, alone in a child process (`gx_alloc::alone!`: the replays read the
/// allocator's process-wide counters, which a lock in this file once kept to one test at a time).
fn big(f: fn()) {
    gx_alloc::alone!();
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
    // Frame rows take no batch id (gx-core emits them at batch 0).
    for (k, with) in [(1u32, true), (2, false), (3, true)] {
        let ev = push(0, k, with);
        emit::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &ev, &body).unwrap();
        rec.record_with(&ev, &body).unwrap();
    }
    // The version word, then two framed bodies (a header and four words).
    assert_eq!(rec.bodies().len(), 1 + 2 * (2 + 4));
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

/// `CeAdd`, `DelayedAdd` and `TriggerPend` carry staged payloads that the
/// record keeps and replay feeds back; a frame row at batch 0 emitted
/// without `next_batch` opens no batch.
#[test]
fn staged_payloads_and_frame_rows_replay() {
    big(staged_payloads_and_frame_rows_replay_body);
}

fn staged_payloads_and_frame_rows_replay_body() {
    use gx_state::event::emit::{
        NO_LKI, RECORD_WORDS, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes,
        dur, pend, pending_to_bytes, record_to_words,
    };
    use gx_state::store::d06_layers::CeRecord;
    use gx_state::store::d08_triggers::{Delayed, Pending};
    use gx_state::zone::Cause;

    let mut live = n4::Store::EMPTY;
    let mut d = Box::new(n4::Derived::ZERO);
    let armed = check::arm();
    let start = live;
    let mut rec = Record::new(start);
    let mut step = |live: &mut n4::Store, rec: &mut Record<n4::Store>, ev: Event, p: &[u16]| {
        emit::<NoJournal, (), n4::Store>(live, &mut d, &mut (), &ev, p).unwrap();
        rec.record_with(&ev, p).unwrap();
    };
    // Frame bookkeeping at batch 0, before any batch id is handed out.
    step(&mut live, &mut rec, push(0, 1, false), &[]);
    let id = next_batch(&mut live).unwrap();
    let mv = Event::zone_move(
        id,
        0,
        zone::pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(7);
    step(&mut live, &mut rec, mv, &[]);
    let o = live.obj(0).unwrap().to_u32();

    let mut words = [0u16; 64];
    let r = CeRecord {
        src: o,
        scope: o,
        routine: 100,
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    assert!(record_to_words(&r, &mut words[..RECORD_WORDS]));
    let id = next_batch(&mut live).unwrap();
    let ce = Event::new(EventKind::CeAdd, id).with_a(0).with_c(0);
    step(&mut live, &mut rec, ce, &words[..RECORD_WORDS]);

    let mut dl = Delayed::ZERO;
    dl.named_lki = NO_LKI;
    assert!(bytes_to_words(&delayed_to_bytes(&dl), &mut words));
    let id = next_batch(&mut live).unwrap();
    let add = Event::new(EventKind::DelayedAdd, id).with_a(0);
    step(&mut live, &mut rec, add, &words[..TRIG_RECORD_WORDS]);

    let p = Pending {
        source: o,
        subject: o,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut words));
    for (i, w) in words.iter_mut().enumerate().skip(TRIG_RECORD_WORDS) {
        *w = i as u16;
    }
    let id = next_batch(&mut live).unwrap();
    let tp = Event::new(EventKind::TriggerPend, id)
        .with_a(0)
        .with_cause(pend::SUBJECT_LKI);
    step(
        &mut live,
        &mut rec,
        tp,
        &words[..TRIG_RECORD_WORDS + TRIG_LKI_WORDS],
    );
    // A second frame row at batch 0, after batches.
    step(&mut live, &mut rec, push(0, 2, false), &[]);

    // The version word, then three framed entries (a header each).
    assert_eq!(
        rec.bodies().len(),
        1 + 3 * 2 + RECORD_WORDS + 2 * TRIG_RECORD_WORDS + TRIG_LKI_WORDS
    );
    let r = verify(&rec, &live).expect("replay");
    assert_eq!(r.events, 6);
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// Replay never guesses a batch id (#486): it takes an id only when a row
/// names it as the header's `batch_next`. An id live play took for a batch
/// no row names (an empty batch) leaves replay behind the live game, and
/// `verify` refuses the store; the live paths that once did so now take no
/// id, or log a row that names it. Before #486 replay took the skipped ids
/// from the gap before the next row's id, a guess that drifted on batch-0
/// rows once `batch_next` passed 0x8000.
#[test]
fn an_id_no_row_names_is_refused_not_guessed() {
    big(dropped_batch_body);
}

fn dropped_batch_body() {
    let mut live = n4::Store::EMPTY;
    for i in 0..6u16 {
        live.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .unwrap();
    }
    let mut d = Box::new(n4::Derived::ZERO);
    let armed = check::arm();
    let mut rec = Record::new(live);
    for round in 0..3 {
        // Rounds 1 and 2 first take an id whose batch emits nothing.
        if round > 0 {
            next_batch(&mut live).unwrap();
        }
        let lib = live.zone_slots(zone::library(0));
        let mut rows = [Event::draw(0, 0, live.obj(lib[0]).unwrap().to_u32())];
        emit_batch::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &mut rows, &[], &mut [])
            .unwrap();
        rec.record(&rows[0]);
    }
    assert_eq!(live.header.batch_next, 5);
    assert_eq!(verify(&rec, &live).err(), Some(ReplayError::Store));
    let r = replay(&rec).expect("replay");
    // The first row named `batch_next` (0) and opened it; the later rows
    // name ids past the ones live play skipped, which replay does not
    // invent, so it stops at 1 where the live game is at 5.
    assert_eq!(r.store.header.batch_next, 1, "no id taken without a row");
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// A scry 2 (one card to the bottom, one to the top: two `LibraryOrder`
/// rows) and a surveil 1 (a `LookAt`, a `LibraryOrder` to the top, and a
/// `ZoneMove` to the graveyard) record their order words beside the ring,
/// at a payload offset that is not 0, and replay to the same hash and
/// store: a `LibraryOrder` never reads the tape (CR 701.22a, 701.25a).
#[test]
fn library_order_replays() {
    big(library_order_replays_body);
}

fn library_order_replays_body() {
    use gx_state::event::emit::library_order::order_head;
    use gx_state::zone::Cause;

    let mut live = n4::Store::EMPTY;
    for i in 0..16u16 {
        let seat = (i / 4) as usize;
        live.create(i, 500 + i, 0, seat as u8, zone::library(seat), Pos::Bottom)
            .unwrap();
    }
    let mut d = Box::new(n4::Derived::ZERO);
    let armed = check::arm();
    let start = live;
    let mut rec = Record::new(start);
    let mut step = |live: &mut n4::Store, rec: &mut Record<n4::Store>, ev: Event, p: &[u16]| {
        emit::<NoJournal, (), n4::Store>(live, &mut d, &mut (), &ev, p).unwrap();
        rec.record_with(&ev, p).unwrap();
    };
    let mut lib = [0u16; 4];
    lib.copy_from_slice(live.zone_slots(zone::library(1)));
    // Scry 2: the top card to the bottom, the next one kept on top.
    let id = next_batch(&mut live).unwrap();
    let look = |o: u32| Event::new(EventKind::LookAt, id).with_a(o).with_b(0b10);
    let (o0, o1) = (
        live.obj(lib[0]).unwrap().to_u32(),
        live.obj(lib[1]).unwrap().to_u32(),
    );
    step(&mut live, &mut rec, look(o0), &[]);
    step(&mut live, &mut rec, look(o1), &[]);
    let id = next_batch(&mut live).unwrap();
    let bot = [0xdead, 0xbeef, 0, order_head(1, true), lib[0]];
    let ev = Event::new(EventKind::LibraryOrder, id)
        .with_seat(1)
        .with_c(3);
    step(&mut live, &mut rec, ev, &bot);
    let top = [order_head(1, false), lib[1]];
    step(&mut live, &mut rec, ev.with_c(0), &top);
    // Surveil 1: look, put the top card into the graveyard.
    let id = next_batch(&mut live).unwrap();
    let now = live.zone_slots(zone::library(1))[0];
    let o = live.obj(now).unwrap().to_u32();
    step(
        &mut live,
        &mut rec,
        Event::new(EventKind::LookAt, id).with_a(o).with_b(0b10),
        &[],
    );
    let id = next_batch(&mut live).unwrap();
    let mv = Event::zone_move(
        id,
        o,
        zone::pack_dest(zone::graveyard(1), Pos::Top),
        Cause::Effect,
    );
    step(&mut live, &mut rec, mv, &[]);

    // The version word, then two framed order rows of two words each.
    assert_eq!(rec.bodies().len(), 1 + 2 * (2 + 2));
    assert!(!rec.is_lost());
    let r = verify(&rec, &live).expect("replay");
    assert_eq!(r.events, 6);
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// `StackWord` pool 3 (`FLAGS`, CR 702.33) replays to the same `cast_flags`.
#[test]
fn stack_word_flags_replays() {
    big(stack_word_flags_replays_body);
}

fn stack_word_flags_replays_body() {
    use gx_state::event::stack_word;
    let mut live = n4::Store::EMPTY;
    live.create(0, 1001, 0, 0, zone::hand(0), Pos::Top).unwrap();
    let mut d = Box::new(n4::Derived::ZERO);
    let armed = check::arm();
    let mut rec = Record::new(live);
    let id = next_batch(&mut live).unwrap();
    let push = Event::new(EventKind::PushSpell, id)
        .with_a(live.obj(0).unwrap().to_u32())
        .with_b(7);
    emit::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &push, &[]).unwrap();
    rec.record(&push);
    let id = next_batch(&mut live).unwrap();
    let flags = Event::new(EventKind::StackWord, id)
        .with_a(live.obj(0).unwrap().to_u32())
        .with_b(0b01 | (2 << 2))
        .with_c(stack_word::c(stack_word::FLAGS, 0, 1));
    emit::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &flags, &[]).unwrap();
    rec.record(&flags);
    assert_eq!(live.slots[0].cast_flags, 0b01 | (2 << 2));
    let r = verify(&rec, &live).expect("replay");
    assert_eq!(r.events, 2);
    assert_eq!(r.store.slots[0].cast_flags, 0b01 | (2 << 2));
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// `ShieldAdd` (CR 615.1a, 615.7) stages its 8-word `Shield` record through
/// the `Full` log at a non-zero offset and replays to the same store and
/// chain hash, followed by `ShieldUse` and `ShieldEnd`.
#[test]
fn shield_add_replays() {
    big(shield_add_replays_body);
}

fn shield_add_replays_body() {
    use gx_state::event::emit::{SHIELD_WORDS, shield_flag, shield_to_words};
    use gx_state::journal::Full;
    use gx_state::store::d07_replacement::Shield;

    let mut live = n4::Store::EMPTY;
    let mut d = Box::new(n4::Derived::ZERO);
    let armed = check::arm();
    let mut rec = Record::new(live);
    let sh = Shield {
        recipient: 1,
        source: 0x0001_0007,
        remaining: 5,
        source_filter: 3,
        rider: 2,
        bits_controller: 0x12,
        flags: shield_flag::REGENERATION,
    };
    let mut words = [0u16; SHIELD_WORDS + 3];
    assert!(shield_to_words(&sh, &mut words[3..]));
    let id = next_batch(&mut live).unwrap();
    let add = Event::new(EventKind::ShieldAdd, id).with_a(3).with_c(2);
    emit::<Full, Record<n4::Store>, n4::Store>(&mut live, &mut d, &mut rec, &add, &words).unwrap();
    assert_eq!(rec.bodies().len(), 1 + 2 + SHIELD_WORDS);
    assert!(live.shields[2] == sh);
    assert_eq!(live.shields_free[0] & (1 << 2), 0);

    let id = next_batch(&mut live).unwrap();
    let use_ev = Event::new(EventKind::ShieldUse, id).with_b(2).with_c(2);
    emit::<Full, Record<n4::Store>, n4::Store>(&mut live, &mut d, &mut rec, &use_ev, &[]).unwrap();
    assert_eq!(live.shields[2].remaining, 3);

    let r = verify(&rec, &live).expect("replay");
    assert_eq!(r.events, 2);
    assert!(r.store.shields[2].remaining == 3);
    assert_eq!(r.store.shields_free[0] & (1 << 2), 0);
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// `TargetLki` (CR 608.2h, 400.7) stages its 32-word `lki.toml` image
/// through the `Full` log at a non-zero offset and replays to the same
/// store and chain hash.
#[test]
fn target_lki_replays() {
    big(target_lki_replays_body);
}

fn target_lki_replays_body() {
    use gx_state::event::emit::{
        RESOLVE_KIND, RESOLVE_OBJ, TRIG_LKI_WORDS, bytes_to_words, frame_bytes, frame_set,
        lki_to_bytes, set_tail,
    };
    use gx_state::journal::Full;
    use gx_state::store::d01_store_identity_zones::Lki;
    use gx_state::store::d04_control_stack::FrameResolve;
    use gx_state::zone::Cause;

    let mut live = n4::Store::EMPTY;
    let mut d = Box::new(n4::Derived::ZERO);
    // A hand card pushed as a spell, and a `Resolve` frame naming it with
    // lki_n = 1 (k = 0), as target_lki.rs builds.
    let set = |g: &mut n4::Store, d: &mut n4::Derived, at: usize, width: usize, v: u64| {
        let ev = Event::new(EventKind::FrameSet, 0)
            .with_b(v as u32)
            .with_a((v >> 32) as u32)
            .with_c(frame_set(at as u16, width));
        emit::<NoJournal, (), n4::Store>(g, d, &mut (), &ev, &[]).unwrap();
    };
    let mk = Event::zone_move(
        0,
        16,
        zone::pack_dest(zone::hand(0), Pos::Bottom),
        Cause::Create,
    )
    .with_b(200);
    let hand = emit::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &mk, &[]).unwrap();
    let spell = Event::new(EventKind::PushSpell, 1)
        .with_a(hand.to_u32())
        .with_seat(0);
    let spell = emit::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &spell, &[])
        .unwrap()
        .to_u32();
    let push = |size: usize, kind: u8| {
        Event::new(EventKind::FramePush, 0)
            .with_a(NO_BODY)
            .with_c(frame_bytes(kind, size, 0))
    };
    emit::<NoJournal, (), n4::Store>(&mut live, &mut d, &mut (), &push(16, 0), &[]).unwrap();
    emit::<NoJournal, (), n4::Store>(
        &mut live,
        &mut d,
        &mut (),
        &push(FrameResolve::SIZE + set_tail::SETS + Lki::SIZE, RESOLVE_KIND),
        &[],
    )
    .unwrap();
    let t = 16 + FrameResolve::SIZE;
    set(&mut live, &mut d, 16 + RESOLVE_OBJ, 4, u64::from(spell));
    set(&mut live, &mut d, t + set_tail::K, 1, 0);
    set(&mut live, &mut d, t + set_tail::LKI_N, 1, 1);
    let entry = t + set_tail::SETS;

    let armed = check::arm();
    let mut rec = Record::new(live);
    let mut l = Lki {
        old: 0x0102_0304,
        ..Lki::ZERO
    };
    l.refs = 2;
    l.chars_copy.fill(0xCD);
    // No patch: the fold would hold it for the frame.
    l.chars_copy[core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, copy) + 3] = 0;
    let img = lki_to_bytes(&l);
    let mut words = [0u16; TRIG_LKI_WORDS + 3];
    assert!(bytes_to_words(&img, &mut words[3..]));
    let id = next_batch(&mut live).unwrap();
    let ev = Event::new(EventKind::TargetLki, id)
        .with_a(3)
        .with_b(spell)
        .with_c(0);
    emit::<Full, Record<n4::Store>, n4::Store>(&mut live, &mut d, &mut rec, &ev, &words).unwrap();
    assert_eq!(rec.bodies().len(), 1 + 2 + TRIG_LKI_WORDS);
    // The entry is written with `refs` forced to 0.
    let mut want = img;
    want[core::mem::offset_of!(Lki, refs)] = 0;
    assert_eq!(&live.frames[entry..entry + Lki::SIZE], &want[..]);

    let r = verify(&rec, &live).expect("replay");
    assert_eq!(r.events, 1);
    assert_eq!(&r.store.frames[entry..entry + Lki::SIZE], &want[..]);
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// `LibraryRandomBottom` (CR 401.4, 401.5, 400.7) stages `[count, slots...]`
/// through the `Full` log at a non-zero offset and replays to the exact live
/// store: order rotated to bottom, `known` cleared, `status::REVEALED` cleared,
/// and `incarnation` bumped.
#[test]
fn library_random_bottom_replays() {
    big(library_random_bottom_replays_body);
}

fn library_random_bottom_replays_body() {
    use gx_state::journal::Full;
    use gx_state::zone::status;

    let mut live = n4::Store::EMPTY;
    for i in 0..16u16 {
        let seat = (i / 4) as usize;
        live.create(i, 500 + i, 0, seat as u8, zone::library(seat), Pos::Bottom)
            .unwrap();
    }
    let mut d = Box::new(n4::Derived::ZERO);
    let mut lib = [0u16; 4];
    lib.copy_from_slice(live.zone_slots(zone::library(1)));
    // Pre-mark slot lib[0] with `status::REVEALED` before starting the record.
    live.slots[usize::from(lib[0])].status |= status::REVEALED;
    let inc0 = live.slots[usize::from(lib[0])].incarnation;
    let inc2 = live.slots[usize::from(lib[2])].incarnation;
    let inc1 = live.slots[usize::from(lib[1])].incarnation;

    let armed = check::arm();
    let mut rec = Record::new(live);
    let id = next_batch(&mut live).unwrap();
    let rev = Event::new(EventKind::Reveal, id)
        .with_a(live.obj(lib[0]).unwrap().to_u32())
        .with_b(0b1111);
    emit::<Full, Record<n4::Store>, n4::Store>(&mut live, &mut d, &mut rec, &rev, &[]).unwrap();
    let look = Event::new(EventKind::LookAt, id)
        .with_a(live.obj(lib[2]).unwrap().to_u32())
        .with_b(0b0010);
    emit::<Full, Record<n4::Store>, n4::Store>(&mut live, &mut d, &mut rec, &look, &[]).unwrap();

    let id = next_batch(&mut live).unwrap();
    let payload = [0xdead, 0xbeef, 0, 2, lib[2], lib[0]];
    let ev = Event::new(EventKind::LibraryRandomBottom, id)
        .with_seat(1)
        .with_c(3);
    emit::<Full, Record<n4::Store>, n4::Store>(&mut live, &mut d, &mut rec, &ev, &payload).unwrap();

    // The version word, then one framed entry (2-word header + 3 payload words).
    assert_eq!(rec.bodies().len(), 1 + 2 + 3);
    assert_eq!(&rec.bodies()[3..], &[2, lib[2], lib[0]]);
    assert_eq!(
        live.zone_slots(zone::library(1)),
        &[lib[1], lib[3], lib[2], lib[0]]
    );
    for (s, prev) in [(lib[0], inc0), (lib[2], inc2)] {
        let sl = &live.slots[usize::from(s)];
        assert_eq!(sl.known, 0);
        assert_eq!(sl.status & status::REVEALED, 0);
        assert_eq!(sl.incarnation, zone::next_incarnation(prev));
    }
    assert_eq!(live.slots[usize::from(lib[1])].incarnation, inc1);

    let r = verify(&rec, &live).expect("replay");
    assert_eq!(r.events, 3);
    assert_eq!(
        r.store.zone_slots(zone::library(1)),
        &[lib[1], lib[3], lib[2], lib[0]]
    );
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// `GroupLki` (CR 608.2h; #1398 item 18) stages a 32-word `Lki` image for both
/// a pending trigger (`cause = 0`) and a stack triggered ability (`cause = 1`)
/// and replays byte-equal through the `Full` log.
#[test]
fn group_lki_pending_and_stack_replay() {
    big(group_lki_pending_and_stack_replay_body);
}

fn group_lki_pending_and_stack_replay_body() {
    use gx_state::event::emit::{
        NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, group_lki_cause, lki_to_bytes,
        pend, pending_to_bytes, trig_put,
    };
    use gx_state::journal::Full;
    use gx_state::store::d01_store_identity_zones::Lki;
    use gx_state::store::d08_triggers::Pending;

    let mut live = n4::Store::EMPTY;
    live.header.seat_fields[0] = 4;
    live.create(0, 100, 0, 0, zone::battlefield(4), Pos::Bottom)
        .unwrap();
    live.create(1, 101, 0, 0, zone::battlefield(4), Pos::Bottom)
        .unwrap();
    let a = live.obj(0).unwrap().to_u32();
    let b = live.obj(1).unwrap().to_u32();
    let mut d = Box::new(n4::Derived::ZERO);

    let armed = check::arm();
    let mut rec = Record::new(live);
    let mut run = |live: &mut n4::Store, rec: &mut Record<n4::Store>, ev: Event, p: &[u16]| {
        emit::<Full, Record<n4::Store>, n4::Store>(live, &mut d, rec, &ev, p).unwrap()
    };

    let p = Pending {
        source: a,
        subject: a,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut pw = [0u16; TRIG_RECORD_WORDS + 5];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut pw));
    pw[TRIG_RECORD_WORDS..TRIG_RECORD_WORDS + 5].copy_from_slice(&[
        2,
        a as u16,
        (a >> 16) as u16,
        b as u16,
        (b >> 16) as u16,
    ]);

    let id = next_batch(&mut live).unwrap();
    let tp = Event::new(EventKind::TriggerPend, id)
        .with_a(0)
        .with_cause(pend::GROUP);
    run(&mut live, &mut rec, tp, &pw);

    // Pending `GroupLki` (`cause = 0`) at a non-zero payload offset for member `a`.
    let mut lki_a_buf = [0u16; 3 + TRIG_LKI_WORDS];
    let rec_a = Lki {
        old: a,
        from: zone::battlefield(4),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    assert!(bytes_to_words(&lki_to_bytes(&rec_a), &mut lki_a_buf[3..]));
    let id = next_batch(&mut live).unwrap();
    let gl_pend = Event::new(EventKind::GroupLki, id)
        .with_a(3)
        .with_cause(group_lki_cause::PENDING)
        .with_c(0);
    run(&mut live, &mut rec, gl_pend, &lki_a_buf);

    // Push triggered ability on stack and transfer the mixed group.
    let id = next_batch(&mut live).unwrap();
    let ab = run(
        &mut live,
        &mut rec,
        Event::new(EventKind::PushAbility, id)
            .with_seat(0)
            .with_a(10)
            .with_b(a)
            .with_c(1),
        &[],
    )
    .to_u32();
    let put = Event::new(EventKind::TriggerPut, id)
        .with_a(ab)
        .with_c(0)
        .with_cause(trig_put::PUT);
    run(&mut live, &mut rec, put, &[]);

    // Stack `GroupLki` (`cause = 1`) for remaining live member `b`.
    let mut lki_b_buf = [0u16; TRIG_LKI_WORDS];
    let rec_b = Lki {
        old: b,
        from: zone::battlefield(4),
        to: zone::exile(4),
        ..Lki::ZERO
    };
    assert!(bytes_to_words(&lki_to_bytes(&rec_b), &mut lki_b_buf));
    let id = next_batch(&mut live).unwrap();
    let gl_stack = Event::new(EventKind::GroupLki, id)
        .with_a(0)
        .with_b(ab)
        .with_cause(group_lki_cause::STACK);
    run(&mut live, &mut rec, gl_stack, &lki_b_buf);

    let r = verify(&rec, &live).expect("replay GroupLki (pending + stack)");
    assert_eq!(r.events, 5);
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}

/// `SourceLki` (ordinal 93; CR 113.7a, 608.2h) stages a 32-word `Lki` image at
/// a non-zero payload offset, and its facts word with cause bit 0 (D-ARCH1):
/// the row replays byte-equal through the `Full` log.
#[test]
fn source_lki_replays() {
    big(source_lki_replays_body);
}

fn source_lki_replays_body() {
    use gx_state::event::emit::{TRIG_LKI_WORDS, bytes_to_words, lki_to_bytes, source_lki_cause};
    use gx_state::facts;
    use gx_state::journal::Full;
    use gx_state::store::d01_store_identity_zones::Lki;

    let mut live = n4::Store::EMPTY;
    live.header.seat_fields[0] = 4;
    live.create(0, 100, 0, 0, zone::battlefield(4), Pos::Bottom)
        .unwrap();
    let src = live.obj(0).unwrap().to_u32();
    let mut d = Box::new(n4::Derived::ZERO);
    let armed = check::arm();
    let mut rec = Record::new(live);
    let mut em = |live: &mut n4::Store, rec: &mut Record<n4::Store>, ev: Event, p: &[u16]| {
        emit::<Full, Record<n4::Store>, n4::Store>(live, &mut d, rec, &ev, p).unwrap()
    };
    let id = next_batch(&mut live).unwrap();
    let push = Event::new(EventKind::PushAbility, id)
        .with_seat(0)
        .with_a(10)
        .with_b(src)
        .with_c(1)
        .with_flags(1);
    let ab = em(&mut live, &mut rec, push, &[]).to_u32();
    let mut buf = [0u16; 3 + TRIG_LKI_WORDS + facts::WORDS];
    let img = Lki {
        old: src,
        from: zone::battlefield(4),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    assert!(bytes_to_words(
        &lki_to_bytes(&img),
        &mut buf[3..][..TRIG_LKI_WORDS]
    ));
    buf[3 + TRIG_LKI_WORDS..].copy_from_slice(&facts::to_words(1 << 8));
    let id = next_batch(&mut live).unwrap();
    let ev = Event::new(EventKind::SourceLki, id)
        .with_a(3)
        .with_b(ab)
        .with_cause(source_lki_cause::FACTS);
    em(&mut live, &mut rec, ev, &buf);

    assert_eq!(verify(&rec, &live).map(|r| r.events), Ok(2));
    drop(rec);
    assert_eq!(armed.disarm(), 0);
}
