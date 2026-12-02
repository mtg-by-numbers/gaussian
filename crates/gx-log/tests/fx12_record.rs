//! The record's API (#488) and its action stamps (#487): one path records a
//! row, a full buffer is visible at once, a corrupt source nibble is
//! refused, and an action committed before a mark survives a rollback to
//! that mark (docs/hld/03-events-journal.md "Invariants and verify";
//! docs/hld/12-state-blob.md "Replication").

gx_alloc::install!();

use gx_log::replay::{BODY_WORDS, Record, ReplayError, replay, replay_into, verify, verify_into};
use gx_state::event::{Event, EventKind, Purpose, SourceFlag, emit, next_batch};
use gx_state::journal::{Full, FullLog, NoJournal, StagedLog};
use gx_state::store::n4;
use gx_state::zone::{self, Pos};

type St = n4::Store;

/// Seat 0's library of eight cards.
fn start() -> St {
    let mut st = St::EMPTY;
    for i in 0..8u16 {
        st.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .unwrap();
    }
    st
}

/// A record and a live store, on a thread with room for several stores.
fn big(f: fn()) {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

/// A coin and a shuffle reach the tape once, whichever path records them:
/// the game's `Full` log (`append` and `stage` through `emit`) and the
/// caller's `record` and `record_with` give the same tape, and both replay
/// with nothing left on it (a row recorded twice would leave its words
/// behind: `TapeLeft`).
#[test]
fn a_row_is_recorded_once_on_either_path() {
    big(one_path_body);
}

fn one_path_body() {
    let mut live = start();
    let mut d = Box::new(n4::Derived::ZERO);
    let mut game = Box::new(Record::new(live));
    let mut hand = Box::new(Record::new(live));
    let b = next_batch(&mut live).unwrap();
    let coin = Event::chance(b, Purpose::Coin, 2, 1, SourceFlag::Tape);
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut *game, &coin, &[]).unwrap();
    hand.record(&coin);
    let order = [7u16, 6, 5, 4, 3, 2, 1, 0];
    let b = next_batch(&mut live).unwrap();
    let sh = Event::shuffle(b, 0, 0, SourceFlag::Tape);
    emit::<Full, Record<St>, St>(&mut live, &mut d, &mut *game, &sh, &order).unwrap();
    hand.record_with(&sh, &order).unwrap();
    assert!(!game.tape().is_empty());
    assert_eq!(game.tape(), hand.tape(), "one encoding on both paths");
    assert_eq!(game.log.hash(), hand.log.hash());
    for rec in [&game, &hand] {
        assert!(!rec.is_lost());
        let r = verify(rec, &live).expect("replays with the tape used exactly");
        assert_eq!(r.events, 2);
    }
}

/// A staged payload the body buffer cannot hold marks the record lost at
/// once (`is_lost`, and `record_with` returns `RecordFull`), and replay
/// refuses it before folding a row.
#[test]
fn a_full_buffer_is_refused_early_and_explicitly() {
    big(full_body);
}

fn full_body() {
    let st = start();
    let mut rec = Box::new(Record::new(st));
    let words = vec![0u16; BODY_WORDS + 1];
    let ev = Event::new(EventKind::DelayedAdd, 0);
    StagedLog::stage(&mut *rec, &ev, &words);
    assert!(rec.is_lost(), "the overflow is visible after the call");
    assert_eq!(
        rec.bodies().len(),
        1,
        "a refused push writes nothing past the version word"
    );
    assert!(matches!(replay(&rec), Err(ReplayError::RecordFull)));
}

/// A `Chance` row whose source nibble is no `SourceFlag` is refused before
/// replay rewrites the nibble to `Tape`: before #488 it was folded and
/// hashed as a valid row.
#[test]
fn a_corrupt_source_nibble_is_refused() {
    big(nibble_body);
}

fn nibble_body() {
    let mut rec = Box::new(Record::new(start()));
    let ok = Event::chance(0, Purpose::Coin, 2, 1, SourceFlag::Tape);
    rec.record(&ok.with_flags(0x7));
    assert_eq!(replay(&rec).err(), Some(ReplayError::BadRow { index: 0 }));
    let mut rec = Box::new(Record::new(start()));
    let sh = Event::shuffle(0, 0, 0, SourceFlag::Rng).with_flags(0xf);
    rec.record_with(&sh, &[0, 1, 2, 3, 4, 5, 6, 7]).unwrap();
    assert_eq!(replay(&rec).err(), Some(ReplayError::BadRow { index: 0 }));
}

/// An action is pushed at its commit, stamped with the tail after its rows
/// (#487): a mark taken at that tail and rolled back keeps it; a mark taken
/// before its rows drops it with them. Before #487 a restore dropped every
/// action stamped at or after the mark's tail, so the first rollback
/// deleted the committed action.
#[test]
fn an_action_committed_before_a_mark_survives_its_rollback() {
    big(action_body);
}

fn action_body() {
    let mut live = start();
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(live));
    let before = rec.log.mark();
    let b = next_batch(&mut live).unwrap();
    let top = live.obj(live.zone_slots(zone::library(0))[0]).unwrap();
    let draw = Event::draw(b, 0, top.to_u32());
    emit::<NoJournal, (), St>(&mut live, &mut d, &mut (), &draw, &[]).unwrap();
    rec.record(&draw);
    rec.push_action(7).unwrap();
    let at = rec.log.mark();
    rec.restore(at).unwrap();
    assert_eq!(rec.actions(), &[7], "committed before the mark: kept");
    verify(&rec, &live).expect("the record still replays");
    rec.restore(before).unwrap();
    assert!(
        rec.actions().is_empty(),
        "committed after the mark: dropped"
    );
}

/// `FullLog` is dyn-compatible (#488): a record is used as `dyn FullLog`,
/// and its staged side is reached through `staged()` as a `dyn StagedLog`;
/// a log that stages nothing (`()`) answers `None`.
#[test]
fn full_log_is_dyn_compatible() {
    big(dyn_body);
}

fn dyn_body() {
    let mut rec = Box::new(Record::new(start()));
    let log: &mut dyn FullLog = &mut *rec;
    let staged: Option<&mut dyn StagedLog> = log.staged();
    assert!(staged.is_some(), "a record stages");
    log.append(&Event::new(EventKind::Draw, 0));
    assert_eq!(rec.log.len(), 1);
    let mut none = ();
    let plain: &mut dyn FullLog = &mut none;
    assert!(plain.staged().is_none(), "a plain log stages nothing");
}

/// `replay_into` and `verify_into` fold into caller-owned buffers (#488):
/// an eight-seat record verifies on a 1 MiB stack with its store and
/// `derived` boxed, and the store it leaves is the one `replay` returns.
#[test]
fn verify_into_folds_into_caller_buffers() {
    big(into_body);
}

fn into_body() {
    use gx_state::store::n8;
    let mut live = Box::new(n8::Store::EMPTY);
    for i in 0..8u16 {
        live.create(i, 1, 0, 7, zone::library(7), Pos::Bottom)
            .unwrap();
    }
    let mut rec = Box::new(Record::new(*live));
    let mut d = Box::new(n8::Derived::ZERO);
    for _ in 0..3 {
        let top = live
            .obj(live.zone_slots(zone::library(7))[0])
            .unwrap()
            .to_u32();
        let ev = Event::draw(next_batch(&mut *live).unwrap(), 7, top);
        emit::<NoJournal, (), n8::Store>(&mut live, &mut d, &mut (), &ev, &[]).unwrap();
        rec.record(&ev);
    }
    let (st, dv) = (Box::new(n8::Store::EMPTY), Box::new(n8::Derived::ZERO));
    let (st, rec, live) = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let (mut st, mut dv) = (st, dv);
            let f = verify_into(&rec, &live, &mut st, &mut dv).expect("verifies");
            assert_eq!((f.events, f.hash), (3, rec.log.hash()));
            let again = replay_into(&rec, &mut st, &mut dv, |_| {}).expect("replays");
            assert_eq!(again, f);
            (st, rec, live)
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(*st == *live);
    assert!(
        replay(&rec).unwrap().store == *st,
        "the wrapper's store is the buffer's"
    );
}

/// A `LibraryOrder` reaches the body words once, whichever path records it:
/// the game's `Full` log (`stage` from `emit`, which reads the words at `c`)
/// and the caller's `record_with` give the same words and hash, and both
/// replay to the live store.
#[test]
fn a_library_order_is_recorded_once_on_either_path() {
    use gx_state::event::emit::library_order::order_head;
    big(|| {
        let mut live = start();
        let mut d = Box::new(n4::Derived::ZERO);
        let mut game = Box::new(Record::new(live));
        let mut hand = Box::new(Record::new(live));
        let mut lib = [0u16; 8];
        lib.copy_from_slice(live.zone_slots(zone::library(0)));
        let b = next_batch(&mut live).unwrap();
        let words = [9u16, order_head(2, true), lib[1], lib[0]];
        let ev = Event::new(EventKind::LibraryOrder, b)
            .with_seat(0)
            .with_c(1);
        emit::<Full, Record<St>, St>(&mut live, &mut d, &mut *game, &ev, &words).unwrap();
        hand.record_with(&ev, &words).unwrap();
        // The version word and the entry's header, then the words at `c`.
        assert_eq!(&game.bodies()[3..], &words[1..]);
        assert_eq!(game.bodies(), hand.bodies());
        assert_eq!(game.log.hash(), hand.log.hash());
        for rec in [&game, &hand] {
            assert!(!rec.is_lost());
            assert_eq!(verify(rec, &live).expect("replays").events, 1);
        }
    });
}
