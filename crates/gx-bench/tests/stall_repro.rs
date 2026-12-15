//! #1994: the capacity stalls the 32-core scaling sweep found, replayed one
//! game at a time.
//!
//! The sweep (`docs/reports/scaling-32.md`) plays four Commander decks (001, 002,
//! 004, 005, cyclic orders, stand-ins) and stops a game at its first capacity
//! stall. A stall is the same at every worker count, so each one is a property
//! of its (policy, seat order, seed). At the stall the test prints every store
//! pool with its size, how full it got and, for the pool that ran out, what was
//! in it.
//!
//! - [`the_stalls_replay_from_state_blobs`] (the gate): each stall's repro file
//!   in `tests/stall_repro/` holds the state blob of the store at the decision
//!   just before the stall, the decision and its answer, and its cards' Oracle
//!   ids (the format: `stall_repro/blob.rs`). The test decodes the store, links
//!   a program of those cards alone, answers the decision and expects the same
//!   outcome. It reads no deck list and no seed, so a card change elsewhere in
//!   the four decks does not move it.
//!
//! The recorder that cut the files from seed games played them through `play`
//! and is gone with it (#5091); `pair` names a stalling game by seed and
//! rotation. After a store layout change the files are migrated, not re-cut:
//! `python3 tools/bench/stall_repro_migrate.py`. A repro file this build cannot
//! read fails the gate; it never passes silently.
//!
//! It asserts what each game runs out of. Every cause is a capacity at its
//! size: a store layout — the locked-set pool (`06-locked-set.toml`), the slot
//! table and the combatant rows (`crates/gx-state/src/store.rs`) — a
//! `derived` pool (`store-map.toml`) or a `Scratch` staging buffer
//! (`scratch.rs`), so resizing one needs the owner's sign-off; the scratch notes under `.spike/`
//! (untracked) has the measured demand, what filled it and what a raise would cost.

gx_alloc::install!();

#[path = "stall_repro/blob.rs"]
mod blob;
#[path = "stall_repro/loops.rs"]
mod loops;
#[path = "stall_repro/pools.rs"]
mod pools;
#[path = "stall_repro/view_stalls.rs"]
mod view_stalls;

/// A [`BLOBS`] row: the file `stall_repro/<name>.blob` and its outcome.
macro_rules! blob {
    ($name:literal, $e:expr) => {
        (
            $name,
            include_bytes!(concat!("stall_repro/", $name, ".blob")),
            $e,
        )
    };
}

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::Pool as CardPool;
use gx_state::event::EmitStore;
use gx_state::store::n4::Store;
use pools::{capacity_of, holders, pools, view_name};

/// What a replayed game must do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// It stops on a capacity stall with this store pool exhausted, named as
    /// [`pools`] names it: the measured demand is real for the board.
    Full(&'static str),
    /// It stops on a capacity stall of this kind (a `Capacity` variant)
    /// while every store pool has a free row: the buffer that ran out is one
    /// this test cannot read — a `Scratch` staging buffer, or a store pool
    /// holding rows the transition has staged but not yet flushed.
    Unseen(&'static str),
    /// It stops because a `derived` view's own pool ran out, which is not in
    /// the store: the view's name.
    View(&'static str),
}

/// Every repro file (`stall_repro/blob.rs`) and the outcome its replay
/// must give. A file is named for the seed game it was cut from and the
/// first eight digits of the pool fingerprint it was recorded on. A file
/// outlives its seed.
/// Re-recorded under #1994's 72-byte LKI rows, which no older file decodes.
const BLOBS: [(&str, &[u8], Expect); 4] = [
    blob!("uniform-3012-1052-2b2903a4", Expect::Full("slots")),
    blob!("uniform-2301-2404-2b2903a4", Expect::Full("combatants")),
    blob!("uniform-2301-2404-c6d40652", Expect::Unseen("Lki")),
    blob!("uniform-3012-1025-2b2903a4", Expect::Unseen("Slots")),
];

/// `e` as [`Report::outcome`] spells it.
fn want(e: Expect) -> String {
    match e {
        Expect::Full(n) => format!("Full({n})"),
        Expect::Unseen(n) => format!("Unseen({n})"),
        Expect::View(n) => format!("View({n})"),
    }
}

/// What one replayed game did.
struct Report {
    turns: u32,
    decisions: u64,
    end: String,
    /// The capacity the engine named; `None` when the game ended.
    stall: Option<String>,
    /// Each pool: name, size, live rows at the end, and the highest count a
    /// decision saw.
    pools: Vec<(&'static str, usize, usize, usize)>,
    /// What filled the pool that ran out.
    filled_by: String,
}

impl Report {
    fn print(&self, name: &str) {
        println!(
            "{name}: {} turns, {} decisions, {}",
            self.turns, self.decisions, self.end
        );
        for (name, size, at, high) in &self.pools {
            let full = if at == size { " FULL" } else { "" };
            println!("    {name:17} {at:4}/{size:<4} high {high:4}{full}");
        }
        if let Some(msg) = &self.stall {
            match capacity_of(msg) {
                Some((what, need, free)) => {
                    println!("    the engine said {what}, need {need}, free {free}")
                }
                None => println!("    the engine said {msg}"),
            }
            println!("    filled by {}", self.filled_by);
        }
    }

    /// The one pool with no free row left, if exactly one is. The slot
    /// table's two readings (`slots` and its free bitmap) are one capacity.
    fn full(&self) -> Option<&'static str> {
        let mut names: Vec<&'static str> = Vec::new();
        for p in self.pools.iter().filter(|p| p.2 == p.1).map(|p| p.0) {
            let n = if p == "slots (bitmap)" { "slots" } else { p };
            if !names.contains(&n) {
                names.push(n);
            }
        }
        match names.len() {
            0 => None,
            1 => Some(names[0]),
            _ => Some("several"),
        }
    }

    /// What the game did, as an [`Expect`] spells it.
    fn outcome(&self) -> String {
        pools::outcome_of(self.stall.as_deref(), self.full())
    }
}

/// The report of a game that stopped at store `g` with `end` and `stall`;
/// `high` is each pool's highest count over the game.
fn report_of(
    g: &Store,
    names: &[String],
    (turns, decisions): (u32, u64),
    end: String,
    stall: Option<String>,
    high: Vec<usize>,
) -> Report {
    let now = pools(g);
    let filled_by = match stall.as_deref().and_then(capacity_of) {
        None => String::new(),
        Some((what, need, _)) if what == "View" => {
            format!("the {} view's pool, in derived", view_name(need))
        }
        Some(_) => match now.iter().find(|p| p.live == p.size) {
            Some(p) => format!("{}: {}", p.name, holders(p.name, g, names)),
            None => {
                "no store pool: a Scratch staging buffer or a pool full of staged rows".to_owned()
            }
        },
    };
    Report {
        turns,
        decisions,
        end,
        stall,
        pools: now
            .iter()
            .zip(high)
            .map(|(p, h)| (p.name, p.size, p.live, h.max(p.live)))
            .collect(),
        filled_by,
    }
}

#[test]
fn the_stalls_replay_from_state_blobs() {
    let pool = match CardPool::load() {
        Ok(p) => p,
        Err(Missing::Absent) => {
            println!("stall_repro: SKIP: card data is absent");
            return;
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut bad = Vec::new();
    for &(stem, file, expect) in &BLOBS {
        let name = format!("{stem}.blob");
        let read = blob::read(file).and_then(|r| Ok((blob::program(&pool, &r.ids)?, r)));
        let (l, r) = match read {
            Ok(x) => x,
            Err(why) => {
                bad.push(format!("{name}: {why}"));
                continue;
            }
        };
        // IR_VERSION (a hash of gx-ir's sources) is information only: named when an outcome moves.
        let now = gx_front::ir::IR_VERSION;
        let ir = if r.ir == now {
            String::new()
        } else {
            format!(" (IR {:08x} -> {now:08x} since recording)", r.ir)
        };
        // The file is binary and names no card.
        if let Some(n) = l
            .names
            .iter()
            .find(|n| n.len() >= 4 && contains(file, n.as_bytes()))
        {
            bad.push(format!("{name} holds a card name ({} bytes)", n.len()));
        }
        let mut runs = Vec::new();
        for _ in 0..2 {
            match blob::replay(&r, &l) {
                Ok((mut g, Ok(stall))) => {
                    let turns = EmitStore::regions(&mut *g).turn_plan.turn_no;
                    let end = "capacity stall, from its blob".to_owned();
                    let high = vec![0; pools(&g).len()];
                    runs.push(report_of(&g, &l.names, (turns, 0), end, Some(stall), high));
                }
                Ok((_, Err(other))) => bad.push(format!("{name}: {other}, no stall{ir}")),
                Err(why) => bad.push(format!("{name}: {why}")),
            }
        }
        let [one, two] = &runs[..] else { continue };
        one.print(&name);
        let got = one.outcome();
        if two.outcome() != got || two.stall != one.stall {
            bad.push(format!("{name}: two replays of its blob differ"));
        }
        if got != want(expect) {
            bad.push(format!("{name}: {got}, wanted {}{ir}", want(expect)));
        }
    }
    if !bad.is_empty() {
        bad.push(
            "a repro moved or no longer reads: after a layout change, migrate it with \
             tools/bench/stall_repro_migrate.py"
                .to_owned(),
        );
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// A repro file this build cannot read is an error that says why, never a
/// pass: another file format, another store layout, a truncation, a changed
/// byte in the store blob. Another `IR_VERSION` still reads: it is
/// information only.
#[test]
fn a_repro_this_build_cannot_read_is_an_error() {
    use gx_blob::StoreCodec;
    // A view stall spells its view, and a non-capacity error never reads as Ends.
    assert_eq!(want(Expect::View("chars")), "View(chars)");
    assert_eq!(pools::error_end("OutOfRange"), "error (OutOfRange)");
    assert_eq!(
        pools::outcome_of(Some("OutOfRange"), None),
        "Error(OutOfRange)"
    );
    let file = BLOBS[0].1;
    let r = blob::read(file).expect("the recorded file reads");
    // The writer and the reader agree.
    let again = blob::read(&blob::write(&r)).expect("a written file reads");
    assert_eq!((again.blob, again.ids), (r.blob.clone(), r.ids.clone()));
    let bumped = |at: usize, why: &str| {
        let mut f = file.to_vec();
        f[at] ^= 0xff;
        let e = blob::read(&f).err().unwrap_or_default();
        assert!(e.contains(why), "byte {at}: {e:?}");
    };
    bumped(0, "not a stall repro");
    bumped(4, "file format");
    let mut f = file.to_vec();
    f[6] ^= 0xff;
    let other = blob::read(&f).expect("another IR_VERSION reads");
    assert_eq!(
        other.ir,
        r.ir ^ 0xff,
        "the IR_VERSION is kept as information"
    );
    bumped(10, "store blob schema");
    let short = blob::read(&file[..file.len() - 1])
        .err()
        .unwrap_or_default();
    assert!(short.contains("truncated"), "{short:?}");
    let mut b = r.blob.clone();
    let at = b.len() / 2;
    b[at] ^= 1;
    let mut g = Box::new(Store::EMPTY);
    assert!(g.decode(&b).is_err(), "a changed byte decodes");
}

/// Whether `hay` holds `needle`.
fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}
