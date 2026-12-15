//! The event stream is byte-identical across the w-perf3b changes (P5 (a)
//! control-only emit, P6 `act` with no listener, P10 the undo record, P12
//! trigger placement), and the store needs no pinned number to prove it
//! (03 "Event batches", D4, D6, D7; CR 117.3, 603.3b).
//!
//! Two kinds of check, so that two concurrent changes never edit one number:
//!
//! - **The row stream is pinned** in `stream_hash.pins` (one line per drive:
//!   name, then two numbers: `walk4`/`walk8` pin (rows, row hash),
//!   `search4`/`search8` pin (200, decision hash), and `wipe4`/`wipe8` pin
//!   `log.n ^ (asked << 32)` in the rows field, with the row hash). Long driven games at four and eight seats
//!   hash every `Full` log row in order. A layout or schema change moves no
//!   row, so it never touches the file; an intended change to the event
//!   stream is re-pinned by the pins workflow's `stream` job (`GX_STREAM_PIN=1 cargo test
//!   -p gx-bench --test tests stream_hash::` rewrites the file from this run); a
//!   feature pull request never edits it, and a moved pin is a notice in the
//!   test (`GX_STREAM_REQUIRE=1` makes it an error).
//! - **The store is checked by equality, not by a number.** Two runs of one
//!   stream end at one store hash (that catches nondeterminism). A seeded
//!   walk runs in chunks, each under an undo mark: after the rollback the
//!   store must be byte-equal to the chunk's start, so a store write that
//!   bypasses `emit` (and so the undo journal) fails
//!   (`an_unexplained_store_byte_fails_the_chunk_rollback_*` flip one). A
//!   search probe undone under its mark leaves the whole store (every field,
//!   not the blob, which omits a closed mark buffer and the `pad_*` rows)
//!   equal to the start (D6; CR 734.1), and all 200 probes must run.
//!
//!   The seeded walk is also replayed from its own log, in `tests/replay.rs`:
//!   a `gx_log::replay::Record` fed by the game (each row's staged payload
//!   reaches it through `StagedLog::stage`) rebuilds a byte-equal store with
//!   the same rows and chain hash, and a write undo reverses fails it (#371).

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

/// Steps one undo-marked chunk of the seeded walk takes.
const CHUNK: usize = 24;

macro_rules! drive {
    ($m:ident) => {
        mod $m {
            use super::{CHUNK, HashLog, SEED, fnv};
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

            /// `transition`'s walk under `Full`, every answer index 0:
            /// (rows, row hash, blob hash).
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

            /// A walk with seeded answers, in chunks. Each chunk is run under
            /// an undo mark and rolled back (the store must equal the chunk's
            /// start), then run again for real from the same answers. With
            /// `tamper` one store byte is written outside `emit` before the
            /// rollback. Returns the blob hash after the last chunk and the
            /// answer indices used (a bit mask).
            pub fn undo_walk(chunks: u32, seed: u32, tamper: bool) -> (u64, u64) {
                let (mut w, mut d) = World::started().expect("start");
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let mut keeps = [Event::ZERO; 4];
                let (mut bh, mut seen, mut s) = (SEED, 0u64, seed);
                let armed = gx_alloc::check::arm();
                for c in 0..chunks {
                    let start = blob(&w, &mut buf, SEED);
                    let m = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
                    let mut ans = [0u16; CHUNK];
                    let mut at = d;
                    let mut n = 0;
                    for a in &mut ans {
                        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        *a = ((s >> 16) % u32::from(at.count.max(1))) as u16;
                        seen |= 1 << (*a).min(63);
                        n += 1;
                        match w.apply::<Undo>(&at, *a).expect("probe") {
                            Outcome::Decision(next) => at = next,
                            _ => break,
                        }
                    }
                    if tamper {
                        w.g.cmd_damage[0][0] ^= 1;
                    }
                    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut keeps, &[])
                        .expect("rollback");
                    assert_eq!(
                        blob(&w, &mut buf, SEED),
                        start,
                        "chunk {c}: the rolled-back store is not the chunk's start"
                    );
                    match w.step::<Undo>().expect("re-pose") {
                        Outcome::Decision(first) => d = first,
                        _ => break,
                    }
                    // The same answers, for real.
                    for a in ans.iter().take(n) {
                        match w.apply::<Undo>(&d, *a).expect("advance") {
                            Outcome::Decision(next) => d = next,
                            _ => break,
                        }
                    }
                    bh = blob(&w, &mut buf, bh);
                }
                assert_eq!(armed.disarm(), 0, "the undo walk allocates nothing");
                (bh, seen)
            }

            /// `search_mark`'s loop: each action probed under an `Undo`
            /// mark and its decision hashed; the whole store after the
            /// rollback must equal the store before the mark (the blob alone
            /// cannot: it omits a closed `mark_buffer` and the `pad_*` rows).
            /// The hash returned is of the decisions only. Returns it and the
            /// probes that ran. `bad_at` answers that probe out of range (a
            /// failing apply), `tamper` writes a padding byte after the
            /// rollback (outside `emit`, invisible to the blob).
            pub fn search(probes: u32, bad_at: u32, tamper: bool) -> (u64, u32) {
                let (mut w, mut d) = World::at_cast().expect("at cast");
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let mut keeps = [Event::ZERO; 4];
                let mut before = w.g.clone();
                let (mut h, mut ran) = (SEED, 0);
                let armed = gx_alloc::check::arm();
                for k in 0..probes {
                    let i = if k == bad_at {
                        d.count
                    } else {
                        (k % u32::from(d.count.max(1))) as u16
                    };
                    let start = blob(&w, &mut buf, SEED);
                    *before = *w.g;
                    let m = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
                    let p = match w.apply::<Undo>(&d, i).expect("probe") {
                        Outcome::Decision(p) => Some(p),
                        _ => None,
                    };
                    if let Some(p) = p {
                        h = fnv(h, &[p.kind as u8, p.seat, p.answerer]);
                        h = fnv(h, &p.count.to_le_bytes());
                    }
                    ran += 1;
                    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut keeps, &[])
                        .expect("rollback");
                    if tamper {
                        w.g.pad_order[0] ^= 1;
                    }
                    assert_eq!(
                        blob(&w, &mut buf, SEED),
                        start,
                        "probe {k}: the undone store is not the start"
                    );
                    assert!(
                        *w.g == *before,
                        "probe {k}: the undone store differs from the start in a field the blob omits"
                    );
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
                (h, ran)
            }

            /// `trigger_wipe4`'s board, wiped and placed under `Full`; the
            /// answers are `asked % count`.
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
                let (mut asked, mut seen) = (0u64, 0u64);
                let mut o = {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
                    step::<Full, HashLog, St, StoreRng>(&mut w.g, &mut w.d, &mut log, &mut env)
                };
                let mut bh = SEED;
                while let Ok(Outcome::Decision(d)) = o {
                    let i = (asked % u64::from(d.count.max(1))) as u16;
                    seen |= 1 << i.min(63);
                    o = apply_full(&mut w, &mut log, &d, i);
                    asked += 1;
                    bh = blob(&w, &mut buf, bh);
                }
                assert!(matches!(o, Err(StepError::NoGame)), "placed: {o:?}");
                assert_eq!(armed.disarm(), 0, "the wipe allocates nothing");
                assert!(seen.count_ones() > 1, "the wipe took one answer");
                (log.n ^ asked << 32, log.h, bh)
            }
        }
    };
}

drive!(n4);
drive!(n8);

const PINS: &str = include_str!("stream_hash.pins");

const HEADER: &str = "\
# Row-stream pins of tests/stream_hash.rs: name, rows field, hash field (one drive per line).\n\
# walk4/walk8: (rows, row hash). search4/search8: (200, decision hash). wipe4/wipe8:\n\
# (log.n ^ (asked << 32) in the rows field, row hash).\n\
# Derived: the pins workflow's `stream` job writes this file after an intended change to the\n\
# event stream (GX_STREAM_PIN=1 cargo test -p gx-bench --test tests stream_hash::); a feature\n\
# pull request never edits it (tools/ci/pins.py).\n";

/// Serialises the rewrite of the pins file by tests of one process.
static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn pinned(name: &str) -> Option<(u64, u64)> {
    PINS.lines().find_map(|l| {
        let mut w = l.split('\t');
        (w.next() == Some(name))
            .then(|| Some((w.next()?.parse().ok()?, w.next()?.parse().ok()?)))?
    })
}

/// Checks (rows field, hash field: see the header) of drive `name` against `stream_hash.pins`, or,
/// under `GX_STREAM_PIN`, writes them there.
fn pin(name: &str, rows: u64, hash: u64) {
    if std::env::var_os("GX_STREAM_PIN").is_none() {
        // The pins are derived (the pins workflow's `stream` job, #2741): a feature that moves the
        // stream never edits them, so a mismatch is a notice here and the job re-pins it on main.
        // `GX_STREAM_REQUIRE=1` makes it an error.
        if pinned(name) != Some((rows, hash)) {
            assert!(
                std::env::var_os("GX_STREAM_REQUIRE").is_none(),
                "{name}: the event stream moved (rows, row hash) from its pin"
            );
            eprintln!(
                "{name}: the event stream moved from its pin ({rows}, {hash}); the pins workflow re-pins it"
            );
        }
        return;
    }
    let _g = WRITE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stream_hash.pins");
    let now = std::fs::read_to_string(&path).unwrap_or_default();
    std::fs::write(path, repin(&now, name, rows, hash)).expect("write the pins");
}

/// Every drive the file pins. A pins file holds these names and no others.
const DRIVES: [&str; 6] = ["search4", "search8", "walk4", "walk8", "wipe4", "wipe8"];

/// The pins text rebuilt from `text`: the header, then one line per known drive
/// in name order. A drive's line is kept when it parses (name, rows, hash, three
/// tab fields, the last two `u64`); `name` takes this run's numbers; conflict
/// markers, stale names and malformed lines are dropped, and a known drive
/// with no good line is left out (a pin is never invented).
fn repin(text: &str, name: &str, rows: u64, hash: u64) -> String {
    let mut out = String::from(HEADER);
    for d in DRIVES {
        let kept = if d == name {
            Some((rows, hash))
        } else {
            text.lines().find_map(|l| parse_pin(l, d))
        };
        if let Some((r, h)) = kept {
            out.push_str(&format!("{d}\t{r}\t{h}\n"));
        }
    }
    out
}

/// `(rows, hash)` when `l` is exactly `name<TAB>u64<TAB>u64`.
fn parse_pin(l: &str, name: &str) -> Option<(u64, u64)> {
    let mut w = l.split('\t');
    let (n, r, h) = (w.next()?, w.next()?, w.next()?);
    (n == name && w.next().is_none()).then_some(())?;
    Some((r.parse().ok()?, h.parse().ok()?))
}

#[test]
fn a_repin_keeps_only_known_good_lines() {
    let text = format!(
        "{HEADER}<<<<<<< HEAD\nwalk4\t1\t2\nwalk8\t3\t4\n=======\nwalk8\t9\t9\nold\t5\t6\nwipe4\tx\t7\nsearch4\t1\t2\t3\n>>>>>>> b\n"
    );
    let out = repin(&text, "search8", 10, 11);
    let want = format!("{HEADER}search8\t10\t11\nwalk4\t1\t2\nwalk8\t3\t4\n");
    assert_eq!(out, want);
    for l in out.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.split('\t').collect();
        assert!(DRIVES.contains(&f[0]) && f.len() == 3);
        assert!(f[1].parse::<u64>().is_ok() && f[2].parse::<u64>().is_ok());
    }
}

/// Two runs of one stream end at one (rows, row hash, store hash): that
/// catches nondeterminism.
fn equal_runs(name: &str, run: &dyn Fn() -> (u64, u64, u64)) -> (u64, u64, u64) {
    let first = run();
    assert_eq!(run(), first, "{name}: two runs of one stream differ");
    first
}

#[test]
fn a_long_walk_streams_the_same_rows_and_store() {
    let (rows, hash, _) = equal_runs("walk4", &|| n4::walk(4000));
    pin("walk4", rows, hash);
    let (rows, hash, _) = equal_runs("walk8", &|| n8::walk(4000));
    pin("walk8", rows, hash);
}

#[test]
fn a_seeded_walk_rolls_back_to_each_chunk_start() {
    // Varied answers (the pinned walk takes index 0 throughout), no pin: the
    // check is the rollback equality inside each chunk.
    let (a, seen) = n4::undo_walk(40, 0x5eed, false);
    assert!(seen.count_ones() > 1, "the seeded walk took one answer");
    assert_eq!(
        n4::undo_walk(40, 0x5eed, false).0,
        a,
        "undo4: two runs differ"
    );
    let (a, seen) = n8::undo_walk(40, 0xfeed, false);
    assert!(seen.count_ones() > 1, "the seeded walk took one answer");
    assert_eq!(
        n8::undo_walk(40, 0xfeed, false).0,
        a,
        "undo8: two runs differ"
    );
}

#[test]
#[should_panic(expected = "the rolled-back store is not the chunk's start")]
fn an_unexplained_store_byte_fails_the_chunk_rollback_n4() {
    // One byte written outside `emit` that no undo row explains.
    n4::undo_walk(2, 7, true);
}

#[test]
#[should_panic(expected = "the rolled-back store is not the chunk's start")]
fn an_unexplained_store_byte_fails_the_chunk_rollback_n8() {
    n8::undo_walk(2, 7, true);
}

#[test]
fn search_probes_restore_the_same_store() {
    // Each probe asserts the whole undone store equals its start; the
    // decisions are pinned (no layout byte reaches them), equal across two
    // runs, and all 200 probes ran.
    let ((a, ra), (b, rb)) = (
        n4::search(200, u32::MAX, false),
        n4::search(200, u32::MAX, false),
    );
    assert_eq!((ra, rb), (200, 200), "search4: probes ran");
    assert_eq!(a, b, "search4: two runs differ");
    pin("search4", 200, a);
    let ((a, ra), (b, rb)) = (
        n8::search(200, u32::MAX, false),
        n8::search(200, u32::MAX, false),
    );
    assert_eq!((ra, rb), (200, 200), "search8: probes ran");
    assert_eq!(a, b, "search8: two runs differ");
    pin("search8", 200, a);
}

#[test]
#[should_panic(expected = "differs from the start in a field the blob omits")]
fn a_padding_byte_the_blob_omits_fails_the_probe_n4() {
    n4::search(8, u32::MAX, true);
}

#[test]
#[should_panic(expected = "differs from the start in a field the blob omits")]
fn a_padding_byte_the_blob_omits_fails_the_probe_n8() {
    n8::search(8, u32::MAX, true);
}

#[test]
#[should_panic(expected = "probe: ")]
fn a_failing_probe_apply_fails_the_search() {
    n4::search(200, 3, false);
}

#[test]
fn a_wipe_places_the_same_triggers() {
    let (rows, hash, _) = equal_runs("wipe4", &|| n4::wipe(4));
    pin("wipe4", rows, hash);
    let (rows, hash, _) = equal_runs("wipe8", &|| n8::wipe(4));
    pin("wipe8", rows, hash);
}
