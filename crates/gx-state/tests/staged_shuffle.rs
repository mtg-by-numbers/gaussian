//! `shuffle_order` staging invariants (CR 701.20, 701.24, 103.3; replay
//! determinism; docs/hld/03-events-journal.md "Invariants and verify").
//!
//! `emit` only calls `staged::stage` -> `shuffle_order` after `fold_shuffle`
//! succeeds. Every early-return guard inside `shuffle_order` is therefore
//! unreachable through `emit`:
//!
//! 1. Missing library header, seat out of range, or `len > MAX_SHUFFLE`:
//!    - On `n4::Store` and `n8::Store`, `ZONE_HEADER_IDX` assigns a valid
//!      header to every `seat < N`, and `n4::S <= n8::S == MAX_SHUFFLE`, so
//!      neither a missing header for an in-range seat nor a valid library
//!      longer than `MAX_SHUFFLE` can occur by construction.
//!    - Even when driven with an out-of-range seat, a custom `EmitStore`
//!      missing a library header, or a corrupted `ZoneHeader.len > MAX_SHUFFLE`,
//!      `fold_shuffle` refuses the row before `shuffle_order` runs.
//! 2. `Rng::shuffle` failure:
//!    - Unreachable by construction: `Rng::shuffle` only fails when
//!      `order.len() > MAX_SHUFFLE`, while `shuffle_order` slices a
//!      `[u16; MAX_SHUFFLE]` buffer after filtering `len <= MAX_SHUFFLE`.
//!      An unseeded generator is refused by `fold_shuffle` with
//!      `EmitError::Unseeded`.
//! 3. Short `Tape` (or `Search`) payload:
//!    - Refused by `fold_shuffle` with `EmitError::BadOperand(K::Shuffle)`
//!      before `shuffle_order` runs.

gx_alloc::install!();

use gx_state::event::{
    EmitError, EmitStore, Event, EventKind as K, Regions, RegionsRef, SourceFlag, emit,
};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal, StagedLog};
use gx_state::rng::{ChanceError, ChanceSource, MAX_SHUFFLE, Rng, Xoshiro256, is_permutation};
use gx_state::store::{n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

const _: () = {
    assert!(n4::S <= MAX_SHUFFLE);
    assert!(n8::S <= MAX_SHUFFLE);
};

/// A zero-allocation `FullLog + StagedLog` that counts `stage` and `append`
/// calls and remembers the last staged word slice (up to 16 words).
struct CountingLog {
    stage_calls: usize,
    append_calls: usize,
    last_len: usize,
    last_head: [u16; 16],
}

impl CountingLog {
    const fn new() -> Self {
        Self {
            stage_calls: 0,
            append_calls: 0,
            last_len: 0,
            last_head: [0; 16],
        }
    }

    fn last_words(&self) -> &[u16] {
        let n = self.last_len.min(self.last_head.len());
        &self.last_head[..n]
    }
}

impl FullLog for CountingLog {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, _ev: &Event) {
        self.append_calls += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

impl StagedLog for CountingLog {
    fn stage(&mut self, _ev: &Event, words: &[u16]) {
        self.stage_calls += 1;
        self.last_len = words.len();
        let n = words.len().min(self.last_head.len());
        self.last_head[..n].copy_from_slice(&words[..n]);
    }
}

/// Wrapper around `n4::Store` with a mutable zone-header index so tests can
/// drop a seat's library header entry and verify `fold_shuffle` refuses it.
struct CustomIndexStore {
    inner: Box<St>,
    index: [u8; 256],
}

impl EmitStore for CustomIndexStore {
    type Derived = Dv;
    type Marks = n4::Marks;
    const SLOTS: usize = n4::S;

    fn regions(&mut self) -> Regions<'_, Self::Marks> {
        let mut r = self.inner.regions();
        r.index = &self.index;
        r
    }

    fn regions_ref(&self) -> RegionsRef<'_> {
        let mut r = self.inner.regions_ref();
        r.index = &self.index;
        r
    }
}

/// Seeded four-seat store: seat 0 has a 4-card library, seats 1..4 are empty.
fn seeded_game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(42));
    let mut d = Box::new(Dv::ZERO);
    for i in 0..4u32 {
        let ev = Event::zone_move(
            0,
            i,
            pack_dest(zone::library(0), Pos::Bottom),
            Cause::Create,
        )
        .with_b(100 + i);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    (g, d)
}

/// Positive control: valid `Rng`, `Tape`, `Search`, and empty-library shuffles
/// reach `shuffle_order` and invoke `StagedLog::stage` once per accepted row.
#[test]
fn valid_shuffles_stage_their_order() {
    let (mut g, mut d) = seeded_game();
    let armed = gx_alloc::check::arm();
    let mut log = CountingLog::new();

    // Live Rng shuffle: staged order matches the generator state before fold.
    let rng_before = g.rng().unwrap();
    let mut expected = [0u16; 4];
    Rng::new(rng_before).shuffle(&mut expected).unwrap();
    let ev_rng = Event::shuffle(1, 0, 0, SourceFlag::Rng);
    emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev_rng, &[]).unwrap();
    assert_eq!((log.stage_calls, log.append_calls), (1, 1));
    assert_eq!(log.last_len, 4);
    assert_eq!(log.last_words(), &expected);
    assert!(is_permutation(log.last_words()));

    // Tape shuffle: staged order matches the payload slice at `c`.
    let payload = [99u16, 3, 1, 0, 2];
    let ev_tape = Event::shuffle(2, 0, 1, SourceFlag::Tape);
    emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev_tape, &payload).unwrap();
    assert_eq!((log.stage_calls, log.append_calls), (2, 2));
    assert_eq!(log.last_words(), &[3, 1, 0, 2]);

    // Search shuffle: staged order also comes from the payload slice at `c`.
    let ev_search = Event::shuffle(3, 0, 1, SourceFlag::Search);
    emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev_search, &payload).unwrap();
    assert_eq!((log.stage_calls, log.append_calls), (3, 3));
    assert_eq!(log.last_words(), &[3, 1, 0, 2]);

    // Empty library (seat 1): both Rng and Tape stage an empty order slice.
    let ev_empty_rng = Event::shuffle(4, 1, 0, SourceFlag::Rng);
    emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev_empty_rng, &[]).unwrap();
    assert_eq!((log.stage_calls, log.append_calls), (4, 4));
    assert_eq!(log.last_len, 0);

    let ev_empty_tape = Event::shuffle(5, 1, 0, SourceFlag::Tape);
    emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev_empty_tape, &[]).unwrap();
    assert_eq!((log.stage_calls, log.append_calls), (5, 5));
    assert_eq!(log.last_len, 0);

    assert_eq!(armed.disarm(), 0);
}

/// Path 1 (seat out of range and missing library header): standard layouts
/// always have a library header for every `seat < N`; out-of-range seats and a
/// custom store missing a library header are both refused by `fold_shuffle`
/// before `shuffle_order` runs, staging nothing and leaving the store intact.
#[test]
fn missing_library_header_and_bad_seat_refused_before_staging() {
    // Standard layouts assign a valid library header to every seat by construction.
    for s in 0..n4::N {
        let h = zone::header_of(&n4::ZONE_HEADER_IDX, zone::library(s));
        assert!(h.is_some_and(|i| i < n4::ZONES), "n4 seat {s}");
    }
    for s in 0..n8::N {
        let h = zone::header_of(&n8::ZONE_HEADER_IDX, zone::library(s));
        assert!(h.is_some_and(|i| i < n8::ZONES), "n8 seat {s}");
    }

    let (mut g, mut d) = seeded_game();
    let snap = Box::new(*g);
    let armed = gx_alloc::check::arm();
    let mut log = CountingLog::new();

    // Seat out of range (>= n4::N) for both Rng and Tape.
    for src in [SourceFlag::Rng, SourceFlag::Tape, SourceFlag::Search] {
        let ev = Event::shuffle(1, n4::N as u8, 0, src);
        let res = emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev, &[0, 1, 2, 3]);
        assert_eq!(res, Err(EmitError::BadOperand(K::Shuffle)));
        assert_eq!((log.stage_calls, log.append_calls), (0, 0));
        assert!(*g == *snap);
    }

    assert_eq!(armed.disarm(), 0);

    // Seat 0 with its library header removed from the zone index (unreachable on
    // `n4::Store`/`n8::Store` because `ZONE_HEADER_IDX` is static).
    let mut index = n4::ZONE_HEADER_IDX;
    index[zone::library(0) as usize] = zone::NONE;
    let mut custom = CustomIndexStore { inner: g, index };
    let armed = gx_alloc::check::arm();

    for src in [SourceFlag::Rng, SourceFlag::Tape, SourceFlag::Search] {
        let ev = Event::shuffle(1, 0, 0, src);
        let res = emit::<Full, CountingLog, CustomIndexStore>(
            &mut custom,
            &mut d,
            &mut log,
            &ev,
            &[3, 2, 1, 0],
        );
        assert_eq!(res, Err(EmitError::BadOperand(K::Shuffle)));
        assert_eq!((log.stage_calls, log.append_calls), (0, 0));
        assert!(*custom.inner == *snap);
    }

    assert_eq!(armed.disarm(), 0);
}

/// Path 1 (library longer than `MAX_SHUFFLE`): unreachable on any valid store
/// (`n4::S = 640`, `n8::S = 1280 == MAX_SHUFFLE`), and even a corrupted
/// `ZoneHeader.len > MAX_SHUFFLE` is refused by `fold_shuffle` before
/// `shuffle_order` runs.
#[test]
fn library_longer_than_max_shuffle_refused_before_staging() {
    let (mut g, mut d) = seeded_game();
    let h = zone::header_of(&n4::ZONE_HEADER_IDX, zone::library(0)).unwrap();
    g.zones[h].len = (MAX_SHUFFLE + 1) as u16;
    let snap = Box::new(*g);
    let armed = gx_alloc::check::arm();
    let mut log = CountingLog::new();

    for src in [SourceFlag::Rng, SourceFlag::Tape, SourceFlag::Search] {
        let ev = Event::shuffle(1, 0, 0, src);
        let res = emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev, &[]);
        assert_eq!(res, Err(EmitError::BadOperand(K::Shuffle)));
        assert_eq!((log.stage_calls, log.append_calls), (0, 0));
        assert!(*g == *snap);
    }

    assert_eq!(armed.disarm(), 0);
}

/// Path 2 (`Rng::shuffle` failure): unreachable by construction inside
/// `shuffle_order` because `Rng::shuffle` only fails for `len > MAX_SHUFFLE`,
/// which both `fold_shuffle` and `shuffle_order`'s header filter reject first.
/// An unseeded store is likewise refused by `fold_shuffle` (`EmitError::Unseeded`).
#[test]
fn rng_shuffle_error_is_unreachable_and_unseeded_is_refused() {
    let (mut g, mut d) = seeded_game();
    g.header.rng = [0u8; 32];
    let snap = Box::new(*g);
    let armed = gx_alloc::check::arm();
    let mut log = CountingLog::new();

    // Unseeded Rng shuffle is refused before staging.
    let ev = Event::shuffle(1, 0, 0, SourceFlag::Rng);
    let res = emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev, &[]);
    assert_eq!(res, Err(EmitError::Unseeded));
    assert_eq!((log.stage_calls, log.append_calls), (0, 0));
    assert!(*g == *snap);

    // Pin that `Rng::shuffle` succeeds at `MAX_SHUFFLE` and only fails above it.
    let mut max_buf = [0u16; MAX_SHUFFLE];
    assert_eq!(
        Rng::new(Xoshiro256::from_seed(1)).shuffle(&mut max_buf),
        Ok(())
    );
    let mut over_buf = [0u16; MAX_SHUFFLE + 1];
    assert!(matches!(
        Rng::new(Xoshiro256::from_seed(1)).shuffle(&mut over_buf),
        Err(ChanceError::BadAsk(_))
    ));

    assert_eq!(armed.disarm(), 0);
}

/// Path 3 (short `Tape` or `Search` payload, or invalid source nibble):
/// `fold_shuffle` refuses the row with `EmitError::BadOperand(K::Shuffle)`
/// before `shuffle_order` runs, staging nothing and leaving the store intact.
#[test]
fn short_tape_payload_refused_before_staging() {
    let (mut g, mut d) = seeded_game();
    let snap = Box::new(*g);
    let armed = gx_alloc::check::arm();
    let mut log = CountingLog::new();

    let cases: &[(u32, &[u16])] = &[
        (0, &[]),
        (0, &[0, 1, 2]),     // 3 words for a 4-card library
        (1, &[3, 2, 1, 0]),  // offset 1 + 4 > payload.len()
        (10, &[3, 2, 1, 0]), // offset past end of payload
    ];
    for src in [SourceFlag::Tape, SourceFlag::Search] {
        for &(offset, payload) in cases {
            let ev = Event::shuffle(1, 0, offset, src);
            let res = emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &ev, payload);
            assert_eq!(
                res,
                Err(EmitError::BadOperand(K::Shuffle)),
                "src={src:?} offset={offset} len={}",
                payload.len()
            );
            assert_eq!((log.stage_calls, log.append_calls), (0, 0));
            assert!(*g == *snap);
        }
    }

    // Invalid source flag nibble (not Rng/Tape/Search) is also refused first.
    let bad_flag = Event::new(K::Shuffle, 1).with_seat(0).with_flags(3);
    let res = emit::<Full, CountingLog, St>(&mut g, &mut d, &mut log, &bad_flag, &[3, 2, 1, 0]);
    assert_eq!(res, Err(EmitError::BadOperand(K::Shuffle)));
    assert_eq!((log.stage_calls, log.append_calls), (0, 0));
    assert!(*g == *snap);

    assert_eq!(armed.disarm(), 0);
}
