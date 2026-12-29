//! Replay: a recorded start, actions, random results and `Full` journal,
//! re-applied to a copy of the start, give the same chain hash and the same
//! final store (docs/hld/03-events-journal.md "Invariants and verify";
//! docs/hld/12-state-blob.md "Replication").

gx_alloc::install!();

use gx_alloc::check;
use gx_log::log::{SCOPE, chain};
use gx_log::replay::{Record, ReplayError, replay, verify};
use gx_state::event::{Event, EventKind, Purpose, SourceFlag, emit, next_batch};
use gx_state::journal::NoJournal;
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};
use gx_state::store::{n4, n8};
use gx_state::zone::{self, Cause, Pos};

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

const N: usize = 4;

/// Seat 0's and seat 1's libraries hold 20 cards each.
fn start() -> n4::Store {
    let mut st = n4::Store::EMPTY;
    for i in 0..40u16 {
        let seat = (i / 20) as usize;
        st.create(i, 1000 + i, 0, seat as u8, zone::library(seat), Pos::Bottom)
            .unwrap();
    }
    st
}

/// Plays a short game on `live` through `emit` and records it: draws, coin
/// flips from a live generator, plays, a destroy, mills, a cease; `tweak`
/// edits one event before it is logged (identity for the honest recording).
/// A coin is logged as an `Rng` row and folds into `live` as its recorded
/// result, as a replay folds it.
fn record(live: &mut n4::Store, tweak: impl Fn(u32, Event) -> Event) -> Record<n4::Store> {
    let mut rec = Record::new(*live);
    let mut d = n4::Derived::ZERO;
    let mut rng = Rng::new(Xoshiro256::from_seed(0x5eed));
    let mut k = 0u32;
    let mut go = |live: &mut n4::Store, rec: &mut Record<n4::Store>, e: Event| {
        let fold = if e.event_kind() == Some(EventKind::Chance) {
            e.with_flags(SourceFlag::Tape as u8)
        } else {
            e
        };
        emit::<NoJournal, (), n4::Store>(live, &mut d, &mut (), &fold, &[]).unwrap();
        // One path records a row (#488): a `Chance` row's result reaches
        // the tape from the row. For a tweaked row the honest row is
        // recorded, then only the ring is rolled back (the tape keeps its
        // result) and the tweaked row logged in its place.
        let t = tweak(k, e);
        let m = rec.log.mark();
        rec.record(&e);
        if t != e {
            rec.log.restore(m).unwrap();
            rec.log.append(&t);
        }
        k += 1;
    };
    for _ in 0..6u16 {
        // Every event carries an id `next_batch` handed out (03 "Event batches").
        let turn = next_batch(live).unwrap();
        let seat = (turn % 2) as u8;
        rec.push_action(0x100 | turn as u32).unwrap();
        let top = live.zone_slots(zone::library(seat as usize))[0];
        let obj = live.obj(top).unwrap().to_u32();
        go(live, &mut rec, Event::draw(turn, seat, obj));
        let v = rng.chance(Purpose::Coin, 2).unwrap();
        go(
            live,
            &mut rec,
            Event::chance(turn, Purpose::Coin, 2, v, SourceFlag::Rng),
        );
        let hand = live.zone_slots(zone::hand(seat as usize))[0];
        let obj = live.obj(hand).unwrap();
        let to = zone::battlefield(N);
        go(
            live,
            &mut rec,
            Event::zone_move(
                turn,
                obj.to_u32(),
                zone::pack_dest(to, Pos::Bottom),
                Cause::Play,
            ),
        );
        let top = live.zone_slots(zone::library(seat as usize))[0];
        let obj = live.obj(top).unwrap();
        let gy = zone::graveyard(seat as usize);
        go(
            live,
            &mut rec,
            Event::zone_move(
                turn,
                obj.to_u32(),
                zone::pack_dest(gy, Pos::Top),
                Cause::Mill,
            ),
        );
    }
    let bf = live.zone_slots(zone::battlefield(N));
    let (a, b) = (bf[0], bf[1]);
    let nine = next_batch(live).unwrap();
    let oa = live.obj(a).unwrap();
    let owner = live.slots[a as usize].owner() as usize;
    let gy = zone::pack_dest(zone::graveyard(owner), Pos::FromTop(1));
    go(
        live,
        &mut rec,
        Event::zone_move(nine, oa.to_u32(), gy, Cause::Destroy),
    );
    let ob = live.obj(b).unwrap();
    let none = zone::pack_dest(zone::NONE, Pos::Top);
    go(
        live,
        &mut rec,
        Event::zone_move(nine, ob.to_u32(), none, Cause::Cease),
    );
    rec
}

fn honest(_: u32, e: Event) -> Event {
    e
}

#[test]
fn move_encoding_round_trips() {
    gx_alloc::alone!();
    for pos in [Pos::Top, Pos::Bottom, Pos::FromTop(1), Pos::FromTop(300)] {
        assert_eq!(zone::unpack_dest(zone::pack_dest(17, pos)), (17, pos));
    }
    assert_eq!(zone::pack_dest(zone::NONE, Pos::Bottom), 0xFF_FFFF);
}

/// Record N events, replay them on a copy of the start: same hash, same store.
#[test]
fn replay_gives_the_same_hash_and_store() {
    gx_alloc::alone!();
    let _s = serial();
    // Several 122 KB stores by value: run on a thread with a larger stack.
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(replay_gives_the_same_hash_and_store_body)
        .unwrap()
        .join()
        .unwrap();
}

fn replay_gives_the_same_hash_and_store_body() {
    let armed = check::arm();
    let mut live = start();
    let rec = record(&mut live, honest);
    assert_eq!(rec.log.len(), 26);
    assert_eq!(rec.actions().len(), 6);
    assert_eq!(rec.tape().len(), 18);
    assert!(live != rec.start);

    // Replay allocates nothing in any scope.
    let before = check::counters(SCOPE);
    let r = verify(&rec, &live).expect("replay");
    assert_eq!(check::counters(SCOPE), before);
    assert_eq!(r.events, 26);
    assert_eq!(r.hash, rec.log.hash());
    assert_eq!(r.hash, chain(rec.log.rows()));
    assert!(r.store == live);

    // Twice, and from a second recording of the same game: identical.
    let again = replay(&rec).unwrap();
    assert_eq!(again.hash, r.hash);
    assert!(again.store == r.store);
    let mut live2 = start();
    let rec2 = record(&mut live2, honest);
    assert_eq!(rec2.log.hash(), rec.log.hash());
    assert_eq!(rec2.tape(), rec.tape());
    drop((rec, rec2));
    assert_eq!(armed.disarm(), 0);
}

/// A changed row changes the hash, even one that changes no store byte (a
/// `Draw` row's unused `b`).
#[test]
fn a_changed_row_changes_the_hash() {
    gx_alloc::alone!();
    let _s = serial();
    let mut live = start();
    let rec = record(&mut live, honest);
    let mut live2 = start();
    let rec2 = record(
        &mut live2,
        |k, e| if k == 4 { e.with_b(e.b ^ 1 << 20) } else { e },
    );
    assert_ne!(rec2.log.hash(), rec.log.hash());
    let r2 = verify(&rec2, &live).unwrap();
    assert_eq!(r2.hash, rec2.log.hash());

    // A different batch id changes the hash too.
    let mut live3 = start();
    let rec3 = record(&mut live3, |k, e| {
        if k == 20 { Event { batch: 99, ..e } } else { e }
    });
    assert_ne!(rec3.log.hash(), rec.log.hash());
}

/// A logged coin that the tape disagrees with stops the replay at that event.
#[test]
fn chance_must_match_the_tape() {
    gx_alloc::alone!();
    let _s = serial();
    let mut live = start();
    let rec = record(&mut live, |k, e| if k == 1 { e.with_b(e.b ^ 1) } else { e });
    match replay(&rec) {
        Err(ReplayError::ChanceValue { index: 1, .. }) => {}
        other => panic!("{:?}", other.err()),
    }
}

/// Random results left over, or missing, are divergences, never a seed fallback.
#[test]
fn tape_must_be_used_exactly() {
    gx_alloc::alone!();
    let _s = serial();
    let mut live = start();
    let mut rec = record(&mut live, honest);
    // A die the ring no longer holds: its result stays on the tape.
    let m = rec.log.mark();
    rec.record(&Event::chance(0, Purpose::Die, 6, 3, SourceFlag::Tape));
    rec.log.restore(m).unwrap();
    assert_eq!(replay(&rec).err(), Some(ReplayError::TapeLeft { draws: 6 }));

    // A coin logged in the ring alone has no result on the tape.
    let mut short = Record::new(start());
    short
        .log
        .append(&Event::chance(0, Purpose::Coin, 2, 0, SourceFlag::Tape));
    assert!(matches!(
        replay(&short).err(),
        Some(ReplayError::Chance {
            index: 0,
            err: ChanceError::Exhausted { .. }
        })
    ));
}

/// A stale object reference and a kind replay does not fold yet both stop it.
#[test]
fn stale_reference_and_unsupported_kind() {
    gx_alloc::alone!();
    let _s = serial();
    let st = start();
    let obj = st.obj(0).unwrap();
    let mut rec = Record::new(st);
    let to = zone::hand(0);
    rec.record(&Event::zone_move(
        0,
        obj.to_u32(),
        zone::pack_dest(to, Pos::Top),
        Cause::Effect,
    ));
    rec.record(&Event::zone_move(
        0,
        obj.to_u32(),
        zone::pack_dest(to, Pos::Top),
        Cause::Effect,
    ));
    assert_eq!(replay(&rec).err(), Some(ReplayError::BadRow { index: 1 }));

    let mut rec = Record::new(start());
    rec.record(&Event::new(EventKind::StickerRemove, 0).with_a(obj.to_u32()));
    assert!(matches!(
        replay(&rec).err(),
        Some(ReplayError::Unsupported { index: 0, .. })
    ));
}

/// The eight-seat layout replays the same way. Its store and `derived` are
/// 278 KB of values, so it runs on a thread with a larger stack.
#[test]
fn eight_seats() {
    gx_alloc::alone!();
    let _s = serial();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(eight_seats_body)
        .unwrap()
        .join()
        .unwrap();
}

fn eight_seats_body() {
    let mut st = n8::Store::EMPTY;
    for i in 0..8u16 {
        st.create(i, 1, 0, 7, zone::library(7), Pos::Bottom)
            .unwrap();
    }
    let mut rec = Record::new(st);
    let mut d = Box::new(n8::Derived::ZERO);
    for _ in 0..3 {
        let top = st.obj(st.zone_slots(zone::library(7))[0]).unwrap().to_u32();
        let ev = Event::draw(next_batch(&mut st).unwrap(), 7, top);
        emit::<NoJournal, (), n8::Store>(&mut st, &mut d, &mut (), &ev, &[]).unwrap();
        rec.record(&ev);
    }
    let r = verify(&rec, &st).unwrap();
    assert_eq!(st.zone_slots(zone::hand(7)).len(), 3);
    assert_eq!(r.events, 3);
}

/// Replay folds what `emit` folds: a `Create`, a tape `Shuffle`, a tap and the
/// draw tally; a `Draw` for no seat is a bad row, never a panic (F4, F5).
#[test]
fn replay_goes_through_emit() {
    gx_alloc::alone!();
    let _s = serial();
    // Several 122 KB stores by value: run on a thread with a larger stack.
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(replay_goes_through_emit_body)
        .unwrap()
        .join()
        .unwrap();
}

fn replay_goes_through_emit_body() {
    let mut live = n4::Store::EMPTY;
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Record::new(live);
    // One recording path for every row (#488): `record_with` stages a
    // shuffle's order (the payload from `c`) and logs the row.
    let mut go = |live: &mut n4::Store, rec: &mut Record<n4::Store>, e: Event, p: &[u16]| {
        emit::<NoJournal, (), n4::Store>(live, &mut d, &mut (), &e, p).unwrap();
        rec.record_with(&e, p).unwrap();
    };
    let zero = next_batch(&mut live).unwrap();
    for i in 0..5u32 {
        let c = Event::zone_move(
            zero,
            i,
            zone::pack_dest(zone::library(1), Pos::Bottom),
            Cause::Create,
        )
        .with_b((50 + i) | (1 << 24));
        go(&mut live, &mut rec, c, &[]);
    }
    let order = [4u16, 2, 0, 1, 3];
    let b = next_batch(&mut live).unwrap();
    go(
        &mut live,
        &mut rec,
        Event::shuffle(b, 1, 0, SourceFlag::Tape),
        &order,
    );
    let top = live
        .obj(live.zone_slots(zone::library(1))[0])
        .unwrap()
        .to_u32();
    let b = next_batch(&mut live).unwrap();
    go(&mut live, &mut rec, Event::draw(b, 1, top), &[]);
    let card = live
        .obj(live.zone_slots(zone::hand(1))[0])
        .unwrap()
        .to_u32();
    let b = next_batch(&mut live).unwrap();
    go(&mut live, &mut rec, Event::tap(b, card), &[]);
    let r = verify(&rec, &live).unwrap();
    assert_eq!(r.events, 8);

    let mut bad = Record::new(n4::Store::EMPTY);
    bad.record(&Event::new(EventKind::Draw, 0));
    assert_eq!(replay(&bad).err(), Some(ReplayError::BadRow { index: 0 }));
}

/// A log longer than the ring has lost its first rows: replay from game
/// start refuses it (it needs the export ring or a blob checkpoint, 14).
#[test]
fn a_wrapped_log_does_not_replay_from_the_start() {
    gx_alloc::alone!();
    let _s = serial();
    let mut rec = Record::new(n4::Store::EMPTY);
    for _ in 0..gx_log::log::RING_ROWS + 3 {
        rec.record(&Event::new(EventKind::Draw, 0));
    }
    assert_eq!(
        replay(&rec).err(),
        Some(ReplayError::Overwritten { oldest: 3 })
    );
}
