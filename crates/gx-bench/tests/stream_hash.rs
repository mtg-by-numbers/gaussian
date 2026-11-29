//! The event stream is byte-identical across the w-perf3b changes (P5 (a)
//! control-only emit, P6 `act` with no listener, P10 the undo record, P12
//! trigger placement), and the store needs no pinned number to prove it
//! (03 "Event batches", D4, D6, D7; CR 117.3, 603.3b).
//!
//! Two kinds of check, so that two concurrent changes never edit one number:
//!
//! - **The row stream is pinned** in `stream_hash.pins` (one line per drive:
//!   name, row count, row hash). Long driven games at four and eight seats
//!   hash every `Full` log row in order. A layout or schema change moves no
//!   row, so it never touches the file; an intended change to the event
//!   stream is re-pinned with `GX_STREAM_PIN=1 cargo test -p gx-bench --test
//!   stream_hash` (it rewrites the file from this run; give the reason in the
//!   commit message, and on a merge conflict regenerate instead of merging).
//! - **The store is checked by equality, not by a number.** Two runs of one
//!   stream end at one store hash; a replay of the answer journal (the
//!   decision indices the first run recorded) on a fresh start reaches the
//!   same rows, row hash and store hash; a search probe undone under its mark
//!   leaves the store byte-equal to the start (D6; CR 734.1).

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
            /// Each answer is index 0, or the next of `journal` when given
            /// (a replay); a live run appends the indices it took to `out`.
            pub fn walk(
                steps: u32,
                journal: Option<&[u16]>,
                out: &mut Vec<u16>,
            ) -> (u64, u64, u64) {
                let (mut w, mut d) = World::started().expect("start");
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let mut log = HashLog::new();
                let mut bh = SEED;
                let armed = gx_alloc::check::arm();
                for k in 0..steps {
                    let i = match journal {
                        Some(j) => match j.get(k as usize) {
                            Some(&i) => i,
                            None => break,
                        },
                        None => 0,
                    };
                    out.push(i);
                    match apply_full(&mut w, &mut log, &d, i).expect("apply") {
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
            /// mark and its decision hashed; the store after the rollback
            /// must equal the store before the mark (the hash returned is
            /// of the decisions only, so no layout byte reaches it).
            pub fn search(probes: u32) -> u64 {
                let (mut w, mut d) = World::at_cast().expect("at cast");
                let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
                let mut keeps = [Event::ZERO; 4];
                let mut h = SEED;
                let armed = gx_alloc::check::arm();
                for k in 0..probes {
                    let i = (k % u32::from(d.count.max(1))) as u16;
                    let start = blob(&w, &mut buf, SEED);
                    let m = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
                    if let Ok(Outcome::Decision(p)) = w.apply::<Undo>(&d, i) {
                        h = fnv(h, &[p.kind as u8, p.seat, p.answerer]);
                        h = fnv(h, &p.count.to_le_bytes());
                    }
                    // A blob is refused while a mark is open (12): the
                    // probe's store is compared after the rollback.
                    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut keeps, &[])
                        .expect("rollback");
                    assert_eq!(
                        blob(&w, &mut buf, SEED),
                        start,
                        "probe {k}: the undone store is not the start"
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
                h
            }

            /// `trigger_wipe4`'s board, wiped and placed under `Full`; the
            /// answers are as in `walk`.
            pub fn wipe(
                watchers: usize,
                journal: Option<&[u16]>,
                out: &mut Vec<u16>,
            ) -> (u64, u64, u64) {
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
                    let i = match journal {
                        Some(j) => j.get(asked as usize).copied().unwrap_or(0),
                        None => (asked % u64::from(d.count.max(1))) as u16,
                    };
                    out.push(i);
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

const PINS: &str = include_str!("stream_hash.pins");

const HEADER: &str = "\
# Row-stream pins of tests/stream_hash.rs: name, rows, row hash (one drive per line).\n\
# A layout or schema change never edits this file. Re-pin after an intended change to\n\
# the event stream with `GX_STREAM_PIN=1 cargo test -p gx-bench --test stream_hash`,\n\
# give the reason in the commit message, and on a merge conflict regenerate, not merge.\n";

/// Serialises the rewrite of the pins file by tests of one process.
static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn pinned(name: &str) -> Option<(u64, u64)> {
    PINS.lines().find_map(|l| {
        let mut w = l.split('\t');
        (w.next() == Some(name))
            .then(|| Some((w.next()?.parse().ok()?, w.next()?.parse().ok()?)))?
    })
}

/// Checks (rows, row hash) of drive `name` against `stream_hash.pins`, or,
/// under `GX_STREAM_PIN`, writes them there.
fn pin(name: &str, rows: u64, hash: u64) {
    if std::env::var_os("GX_STREAM_PIN").is_none() {
        assert_eq!(
            pinned(name),
            Some((rows, hash)),
            "{name}: the event stream moved (rows, row hash); if intended, re-pin with \
             GX_STREAM_PIN=1 cargo test -p gx-bench --test stream_hash"
        );
        return;
    }
    let _g = WRITE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stream_hash.pins");
    let now = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = now
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty() && l.split('\t').next() != Some(name))
        .map(String::from)
        .collect();
    lines.push(format!("{name}\t{rows}\t{hash}"));
    lines.sort();
    let mut text = String::from(HEADER);
    for l in lines {
        text.push_str(&l);
        text.push('\n');
    }
    std::fs::write(path, text).expect("write the pins");
}

type Run<'a> = &'a dyn Fn(Option<&[u16]>, &mut Vec<u16>) -> (u64, u64, u64);

/// Two runs of one stream end at one (rows, row hash, store hash); the
/// journal of the first answers the second, a replay from a fresh start, and
/// reaches the same triple. No number is pinned for the store.
fn equal_runs(name: &str, run: Run) -> (u64, u64, u64) {
    let cap = || Vec::with_capacity(1 << 16);
    let mut journal = cap();
    let first = run(None, &mut journal);
    assert_eq!(
        run(None, &mut cap()),
        first,
        "{name}: two runs of one stream differ"
    );
    assert_eq!(
        run(Some(&journal), &mut cap()),
        first,
        "{name}: the replay left the recording"
    );
    first
}

#[test]
fn a_long_walk_streams_the_same_rows_and_store() {
    let (rows, hash, _) = equal_runs("walk4", &|j, o| n4::walk(4000, j, o));
    pin("walk4", rows, hash);
    let (rows, hash, _) = equal_runs("walk8", &|j, o| n8::walk(4000, j, o));
    pin("walk8", rows, hash);
}

#[test]
fn search_probes_restore_the_same_store() {
    // Each probe asserts the undone store equals its start; the decisions
    // are pinned (no layout byte reaches them) and equal across two runs.
    let (a, b) = (n4::search(200), n4::search(200));
    assert_eq!(a, b, "search4: two runs differ");
    pin("search4", 200, a);
    let (a, b) = (n8::search(200), n8::search(200));
    assert_eq!(a, b, "search8: two runs differ");
    pin("search8", 200, a);
}

#[test]
fn a_wipe_places_the_same_triggers() {
    let (rows, hash, _) = equal_runs("wipe4", &|j, o| n4::wipe(4, j, o));
    pin("wipe4", rows, hash);
    let (rows, hash, _) = equal_runs("wipe8", &|j, o| n8::wipe(4, j, o));
    pin("wipe8", rows, hash);
}
