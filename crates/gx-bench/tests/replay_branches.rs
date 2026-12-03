//! The staged branches of the `Full` log's payload seam, one test each
//! (#438; `gx_state::event::emit::staged::stage`, 03 "Invariants and
//! verify"): a `CeAdd` with a locked set (CR 611.2c), a `DelayedAdd`
//! (CR 603.7) and a `Shuffle` taken from the tape (CR 701.24a).
//!
//! Each row is emitted under the `Full` journal with a `Record` as the log,
//! so the payload reaches the record through the staging seam and not by a
//! caller's hand. The replay must rebuild the live store from the record
//! alone. Each test also feeds a second record the same row with its payload
//! changed and expects `ReplayError::Store`: the store compare sees the
//! payload.

gx_alloc::install!();

use gx_log::replay::{Record, ReplayError, ReplayStore, verify};
use gx_state::event::emit::{
    NO_LKI, RECORD_WORDS, TRIG_RECORD_WORDS, bytes_to_words, ce_scope, delayed_to_bytes, dur,
    record_to_words,
};
use gx_state::event::{Event, EventKind, SourceFlag, emit, next_batch};
use gx_state::journal::Full;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d08_triggers::Delayed;
use gx_state::store::n4;
use gx_state::zone::{self, Pos};

type St = n4::Store;
type Rec = Record<St>;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn big(f: fn()) {
    let _s = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// Twenty cards in seat 0's library.
fn start() -> St {
    let mut st = St::EMPTY;
    for i in 0..20u16 {
        st.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .expect("create");
    }
    st
}

struct Bench {
    live: Box<St>,
    d: Box<n4::Derived>,
    rec: Box<Rec>,
}

impl Bench {
    fn new() -> Self {
        let live = Box::new(start());
        let rec = Box::new(Record::new(*live));
        Self {
            live,
            d: Box::new(n4::Derived::ZERO),
            rec,
        }
    }

    /// Emits `make(batch)` under `Full` into the record, with `payload`.
    fn emit(&mut self, make: impl FnOnce(u16) -> Event, payload: &[u16]) -> Event {
        let batch = next_batch(&mut *self.live).expect("batch");
        let ev = make(batch);
        emit::<Full, Rec, St>(&mut self.live, &mut self.d, &mut self.rec, &ev, payload)
            .expect("emit");
        ev
    }

    /// A second record of `start()` that is given `ev` with `payload` (the
    /// row's words as the caller's hand supplies them).
    fn tampered(&self, ev: &Event, payload: &[u16]) -> Box<Rec> {
        let mut rec = Box::new(Record::new(start()));
        rec.record_with(ev, payload).expect("record");
        rec
    }
}

/// A `CeAdd` whose scope names a locked set stages the record and the set's
/// words (`2 * SET_WORDS` u16): the record holds them, the replay rebuilds
/// the effect row, its free bit, and the locked-set pool.
#[test]
fn a_continuous_effect_with_a_locked_set_replays() {
    big(|| {
        let mut b = Bench::new();
        let top = b.live.zone_slots(zone::library(0))[0];
        let obj = b.live.obj(top).expect("obj").to_u32();
        let rec = CeRecord {
            src: obj,
            scope: ce_scope::SET,
            routine: 100,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        let set_words = <St as ReplayStore>::SET_WORDS;
        let mut words = vec![0u16; RECORD_WORDS + 2 * set_words];
        assert!(record_to_words(&rec, &mut words));
        for (i, w) in words.iter_mut().enumerate().skip(RECORD_WORDS) {
            *w = 0x0101 * (i as u16 - RECORD_WORDS as u16 + 1);
        }
        let ev = b.emit(
            |id| Event::new(EventKind::CeAdd, id).with_a(0).with_c(0),
            &words,
        );
        assert_eq!(
            &b.rec.bodies()[3..],
            &words[..],
            "the record holds the effect record and its locked set"
        );
        let r = verify(&b.rec, &b.live).expect("the effect replays");
        assert_eq!(r.events, 1);

        // The same row with the set's words zeroed: the replayed locked pool
        // differs from the live one.
        let mut zeroed = words.clone();
        zeroed[RECORD_WORDS..].fill(0);
        let bad = b.tampered(&ev, &zeroed);
        assert_eq!(
            verify(&bad, &b.live).err(),
            Some(ReplayError::Store),
            "a replay without the locked set must not match"
        );
    });
}

/// A `DelayedAdd` stages its record (`TRIG_RECORD_WORDS`): the replay
/// rebuilds the delayed row from it.
#[test]
fn a_delayed_trigger_replays() {
    big(|| {
        let mut b = Bench::new();
        let top = b.live.zone_slots(zone::library(0))[0];
        let obj = b.live.obj(top).expect("obj").to_u32();
        let mut dl = Delayed::ZERO;
        dl.named_lki = NO_LKI;
        dl.source = obj;
        dl.routine = 77;
        dl.expires = 9;
        dl.controller = 2;
        let mut words = [0u16; 64];
        assert!(bytes_to_words(&delayed_to_bytes(&dl), &mut words));
        let words = &words[..TRIG_RECORD_WORDS];
        let ev = b.emit(|id| Event::new(EventKind::DelayedAdd, id).with_a(0), words);
        assert_eq!(
            &b.rec.bodies()[3..],
            words,
            "the record holds the delayed record after the version word and its header"
        );
        let r = verify(&b.rec, &b.live).expect("the delayed trigger replays");
        assert_eq!(r.events, 1);

        let mut other = dl;
        other.routine = 78;
        let mut w2 = [0u16; 64];
        assert!(bytes_to_words(&delayed_to_bytes(&other), &mut w2));
        let bad = b.tampered(&ev, &w2[..TRIG_RECORD_WORDS]);
        assert_eq!(
            verify(&bad, &b.live).err(),
            Some(ReplayError::Store),
            "a replay of a different record must not match"
        );
    });
}

/// A kept `Tape` shuffle stages the order the row names at `c`: it goes onto
/// the record's tape and the replay applies it with no generator.
#[test]
fn a_tape_shuffle_replays() {
    big(|| {
        let mut b = Bench::new();
        let order: Vec<u16> = (0..20u16).rev().collect();
        let ev = b.emit(|id| Event::shuffle(id, 0, 0, SourceFlag::Tape), &order);
        assert!(
            !b.rec.tape().is_empty(),
            "the order reached the record's tape"
        );
        let r = verify(&b.rec, &b.live).expect("the shuffle replays");
        assert_eq!(r.events, 1);
        assert!(*b.live != start(), "the shuffle changed the store");

        // The identity order: the same row, a different shuffle.
        let ident: Vec<u16> = (0..20u16).collect();
        let mut other = Box::new(Record::new(start()));
        let mut d = Box::new(n4::Derived::ZERO);
        let mut l2 = Box::new(start());
        let batch = next_batch(&mut *l2).expect("batch");
        let ev2 = Event::shuffle(batch, 0, 0, SourceFlag::Tape);
        emit::<Full, Rec, St>(&mut l2, &mut d, &mut other, &ev2, &ident).expect("emit");
        assert_eq!(ev2.c(), ev.c());
        assert_eq!(
            verify(&other, &b.live).err(),
            Some(ReplayError::Store),
            "a replay of another order must not match"
        );
    });
}
