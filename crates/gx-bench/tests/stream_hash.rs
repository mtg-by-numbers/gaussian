//! The event stream and the store are byte-identical across the w-perf3b
//! changes (P5 (a) control-only emit, P6 `act` with no listener, P10 the
//! undo record, P12 trigger placement): long driven games at four and eight
//! seats hash every `Full` log row in order and the store's blob at fixed
//! points, and the hashes are pinned to the values the tree gave before
//! those changes (03 "Event batches", D4, D6, D7; CR 117.3, 603.3b).

gx_alloc::install!();

use gx_state::event::Event;
use gx_state::journal::{FullLog, FullLogError, FullMark};

/// FNV-1a over bytes, folded into `h`.
fn fnv(mut h: u64, b: &[u8]) -> u64 {
    for &x in b {
        h ^= u64::from(x);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

const SEED: u64 = 0xcbf2_9ce4_8422_2325;

/// A `Full` log that folds every row into one hash and counts rows.
struct HashLog {
    h: u64,
    n: u64,
}

impl HashLog {
    fn new() -> Self {
        Self { h: SEED, n: 0 }
    }
}

impl FullLog for HashLog {
    fn append(&mut self, ev: &Event) {
        self.h = fnv(self.h, &ev.to_bytes());
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.n,
            chain_hash: self.h,
        }
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.n = m.ring_tail;
        self.h = m.chain_hash;
        Ok(())
    }
}

macro_rules! drive {
    ($m:ident) => {
        mod $m {
            use super::{HashLog, SEED, fnv};
            use gx_bench::transition::$m::{N, St, World};
            use gx_blob::StoreCodec;
            use gx_core::act;
            use gx_core::control::{Decision, Env, Outcome, StepError, StoreRng, apply, step};
            use gx_state::event::{Event, open_mark, rollback};
            use gx_state::journal::{Full, Undo};
            use gx_state::zone::{self, Cause, Pos, pack_dest};
            use gx_view::derive::PullCx;
            use gx_view::trig_index::stub as tstub;

            fn blob(w: &World, buf: &mut [u8], h: u64) -> u64 {
                let len = w.g.encode(buf).expect("encode");
                fnv(h, &buf[..len])
            }

            fn apply_full(
                w: &mut World,
                log: &mut HashLog,
                d: &Decision,
                i: u16,
            ) -> Result<Outcome, StepError> {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &w.book, &mut *w.x);
                apply::<Full, HashLog, St, StoreRng>(&mut w.g, &mut w.d, log, &mut env, d.tag, i)
            }

            /// `transition`'s walk under `Full`: (rows, row hash, blob hash).
            pub fn walk(steps: u32) -> (u64, u64, u64) {
                let (mut w, mut d) = World::started().expect("start");
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let mut log = HashLog::new();
                let mut bh = SEED;
                let armed = gx_alloc::check::arm();
                for k in 0..steps {
                    match apply_full(&mut w, &mut log, &d, 0).expect("apply") {
                        Outcome::Decision(next) => d = next,
                        _ => break,
                    }
                    if k % 97 == 0 {
                        bh = blob(&w, &mut buf, bh);
                    }
                }
                bh = blob(&w, &mut buf, bh);
                assert_eq!(armed.disarm(), 0, "the walk allocates nothing");
                (log.n, log.h, bh)
            }

            /// `search_mark`'s loop: each action probed under an `Undo`
            /// mark, its decision hashed, the store hashed after rollback.
            pub fn search(probes: u32) -> u64 {
                let (mut w, mut d) = World::at_cast().expect("at cast");
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let mut keeps = [Event::ZERO; 4];
                let mut h = SEED;
                let armed = gx_alloc::check::arm();
                for k in 0..probes {
                    let i = (k % u32::from(d.count.max(1))) as u16;
                    let m = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
                    if let Ok(Outcome::Decision(p)) = w.apply::<Undo>(&d, i) {
                        h = fnv(h, &[p.kind as u8, p.seat, p.answerer]);
                        h = fnv(h, &p.count.to_le_bytes());
                    }
                    // A blob is refused while a mark is open (12): the
                    // probe's store is hashed through its decision only.
                    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut keeps, &[])
                        .expect("rollback");
                    h = blob(&w, &mut buf, h);
                    match w.step::<Undo>().expect("re-pose") {
                        Outcome::Decision(n) => d = n,
                        _ => break,
                    }
                    // Every eighth probe is kept: the game moves on.
                    if k % 8 == 7 {
                        match w.apply::<Undo>(&d, 0).expect("advance") {
                            Outcome::Decision(n) => d = n,
                            _ => break,
                        }
                    }
                }
                assert_eq!(armed.disarm(), 0, "the search allocates nothing");
                h
            }

            /// `trigger_wipe4`'s board, wiped and placed under `Full`.
            pub fn wipe(watchers: usize) -> (u64, u64, u64) {
                let mut w = World::blank(N as u8, 1).expect("blank");
                let mut ev = [Event::ZERO; 10 * N];
                let mut at = ev.iter_mut();
                for seat in 0..N as u8 {
                    for k in 0..10 {
                        let card = if k < watchers {
                            tstub::OWN_DEATH_WATCH
                        } else {
                            tstub::VANILLA
                        };
                        let o = w.create(seat, card).expect("create");
                        let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
                        if let Some(e) = at.next() {
                            *e = Event::zone_move(0, o.to_u32(), to, Cause::Destroy);
                        }
                    }
                }
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let mut log = HashLog::new();
                let armed = gx_alloc::check::arm();
                {
                    let mut pcx = PullCx::new(&w.book, &mut *w.x);
                    act::act::<Full, HashLog, St>(
                        &mut w.g,
                        &mut w.d,
                        &mut log,
                        &mut pcx,
                        &ev,
                        &[],
                        &[],
                    )
                    .expect("wipe");
                }
                {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
                    let mut cx = gx_core::control::Ctx::<Full, HashLog, St, StoreRng>::new(
                        &mut w.g, &mut w.d, &mut log, &mut env,
                    );
                    gx_core::control::trigger::hook(&mut cx).expect("hook");
                }
                let mut asked = 0u64;
                let mut o = {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
                    step::<Full, HashLog, St, StoreRng>(&mut w.g, &mut w.d, &mut log, &mut env)
                };
                let mut bh = SEED;
                while let Ok(Outcome::Decision(d)) = o {
                    let i = (asked % u64::from(d.count.max(1))) as u16;
                    o = apply_full(&mut w, &mut log, &d, i);
                    asked += 1;
                    bh = blob(&w, &mut buf, bh);
                }
                assert!(matches!(o, Err(StepError::NoGame)), "placed: {o:?}");
                assert_eq!(armed.disarm(), 0, "the wipe allocates nothing");
                (log.n ^ asked << 32, log.h, bh)
            }
        }
    };
}

drive!(n4);
drive!(n8);

/// Pinned before the w-perf3b changes; `GX_PRINT_HASHES=1` prints them.
// Re-pinned once: the seat record gained `lands_played` (CR 305.2), which
// moved store bytes. The row counts and the log row hashes (the first two
// numbers of each triple) did not move, so the event stream is unchanged;
// only the store hashes (the third number, and the search hashes) changed.
// Re-pinned a second time, again with rows and row hashes unchanged: the
// blob header now carries the pinned rules edition 2026-11-06 (it carried
// the older one), and the combat header's attackers flag now lasts until the
// next beginning of combat (CR 508.8).
// Re-pinned a third time, rows and row hashes unchanged: the slot record's
// reserve gave 4 bytes to the attach chain (`attach_head`, `attach_next`;
// CR 701.3), which moved the blob's slot schema.
// Re-pinned a fourth time (#286, tokens, copy effects and face folds): only
// the wipe hashes (`WIPE4`, `WIPE8`) moved; the row counts, the log row
// hashes and the walk and search hashes did not. The cause is read, not
// rebuilt at the older commit: a `chars` entry's copy value is now non-zero in
// the last-known-information records the wipe makes.
// Re-pinned a fifth time, rows and row hashes unchanged: the store header's
// reserve gave 2 bytes to the slot high-water mark (01 "Slot high-water
// mark"), which moved the blob's header schema and every store's bytes.
// Re-pinned a sixth time (REVIEW-main-c078104 F6, F7): one row fewer per
// cleanup, which no longer writes the batch counter into its frame before
// its 514.3a check (the SBA pass reports what it performed instead); the
// turn plan's reserve byte became `step_no`, moving every store hash.
// Re-pinned a seventh time, rows and row hashes unchanged (REVIEW-main-c078104
// F33): the blob hash now covers the header's fields before it (magic,
// schema, level, seats, CR edition, card table length, object count), so
// every blob hash moved.
// Re-pinned a sixth time (REVIEW-main-c078104 F19), rows and row hashes
// unchanged: `TurnBegin` now zeroes every seat's this-turn tallies and the
// attacked-seats masks, so the store bytes after the first turn differ.
const WALK4: (u64, u64, u64) = (34780, 13006669334575297011, 17581908746949825346);
const WALK8: (u64, u64, u64) = (27486, 13862572861210411206, 8311047839423080560);
const SEARCH4: u64 = 6380130603794488453;
const SEARCH8: u64 = 4776673257720901025;
// Moved by REVIEW-main-c078104 F14 (D17): a placed trigger's `PushAbility`
// now precedes its `TriggerPut`, which names the new stack object, and the
// object holds the pending row's LKI rows until `PopStack`; the row count is
// unchanged.
const WIPE4: (u64, u64, u64) = (601295422194, 1827569325496035206, 12263517755840114702);
const WIPE8: (u64, u64, u64) = (1202590844386, 15856522026090138815, 155990505465089679);

fn check<T: PartialEq + core::fmt::Debug>(name: &str, got: T, want: T) {
    if std::env::var_os("GX_PRINT_HASHES").is_some() {
        println!("{name} = {got:?}");
        return;
    }
    assert_eq!(got, want, "{name}: the event stream or the store moved");
}

#[test]
fn a_long_walk_streams_the_same_rows_and_store() {
    check("WALK4", n4::walk(4000), WALK4);
    check("WALK8", n8::walk(4000), WALK8);
}

#[test]
fn search_probes_restore_the_same_store() {
    check("SEARCH4", n4::search(200), SEARCH4);
    check("SEARCH8", n8::search(200), SEARCH8);
}

#[test]
fn a_wipe_places_the_same_triggers() {
    check("WIPE4", n4::wipe(4), WIPE4);
    check("WIPE8", n8::wipe(4), WIPE8);
}
