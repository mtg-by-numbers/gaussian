//! #1994: the capacity stalls the 32-core scaling sweep found, replayed one
//! game at a time.
//!
//! The sweep (`docs/reports/scaling-32.md`) plays `runs/m1-soak.toml`'s four
//! Commander decks (001, 002, 004, 005, cyclic orders, stand-ins) and stops a
//! game at its first capacity stall. A stall is the same at every worker
//! count, so each one is a property of its (policy, seat order, seed). At the
//! stall the test prints every store pool with its size, how full it got and
//! — for the pool that ran out — what was in it.
//!
//! Two tests:
//!
//! - [`the_stalls_replay_from_state_blobs`] (the gate): each stall case's
//!   repro file in `tests/stall_repro/` holds the state blob of the store at
//!   the decision just before the stall, the decision and its answer, and
//!   its cards' Oracle ids (the format: `stall_repro/blob.rs`). The test
//!   decodes the store, links a program of those cards alone, answers the
//!   decision and expects the same outcome. It reads no deck list and no
//!   seed, so a card change elsewhere in the four decks does not move it.
//! - [`the_sweeps_seeds_replay`] (ignored: it plays every case from its seed
//!   over the live card pool, which any card change in the four decks
//!   moves): the recorder. Every game must match its recorded outcome
//!   exactly; [`POOL`] fingerprints the four decks' linked cards and is
//!   information only (`stall_repro: POOL CHANGED` names both).
//!
//! Re-record (after a store layout change, a lowering change
//! to a card a stall uses, or a moved seed game):
//! `STALL_RECORD=1 cargo test --release -p gx-bench --test tests stall_repro:: --
//! --ignored --nocapture`. It rewrites every stall case's repro file, and
//! prints the `POOL` line and an `expect:` line per game to paste into this
//! file; a stall that is gone becomes `Ends`, and its repro file and
//! [`BLOBS`] row go. A repro file this build cannot read fails the gate with
//! that command; it never passes silently. A panic, a game that neither ends
//! nor stalls, or two runs that differ also fail.
//!
//! It asserts what each game runs out of. Every cause is a capacity at its
//! size: a store layout — the locked-set pool (`06-locked-set.toml`), the slot
//! table and the combatant rows (`crates/gx-state/src/store.rs`) — a
//! `derived` pool (`store-map.toml`) or a `Scratch` staging buffer
//! (`scratch.rs`), so resizing one needs the owner's sign-off; `.agy-pr.md`
//! has the measured demand, what filled it and what a raise would cost.

gx_alloc::install!();

#[path = "stall_repro/blob.rs"]
mod blob;
#[path = "stall_repro/cut.rs"]
mod cut;
#[path = "stall_repro/loops.rs"]
mod loops;
#[path = "../examples/play/mod.rs"]
mod play;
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

use std::collections::BTreeMap;
use std::path::Path;

use gx_bench::real::{Missing, Real};
use gx_bench::real_cmdr::link::{self, List, Pool as CardPool};
use gx_bench::real_cmdr::{Reach, SPELLS};
use gx_bench::transition::n4::{Policy, RealWorld, Seating};
use gx_core::control::{Decision, Outcome, game::Options};
use gx_state::event::EmitStore;
use gx_state::journal::Full;
use gx_state::store::n4::Store;
use pools::{capacity_of, holders, pools, view_name};

const M1_SOAK: &str = include_str!("../../../runs/m1-soak.toml");
const IDS: [(&str, &str); 4] = [
    ("001", include_str!("m1/001.ids.tsv")),
    ("002", include_str!("m1/002.ids.tsv")),
    ("004", include_str!("m1/004.ids.tsv")),
    ("005", include_str!("m1/005.ids.tsv")),
];

fn ids(stem: &str) -> Result<String, String> {
    IDS.iter()
        .find(|(s, _)| *s == stem)
        .map(|(_, t)| (*t).to_owned())
        .ok_or_else(|| format!("no list {stem}"))
}

/// The fingerprint of the card pool the stall tables below were recorded on.
const POOL: &str = "2b2903a40942bc85";

/// FNV-1a over `b`, folded into `h`.
fn fnv(mut h: u64, b: &[u8]) -> u64 {
    for &x in b {
        h = (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The fingerprint of the four decks' linked cards: every list line, with the
/// lowered card it resolves to, in list order.
fn fingerprint(pool: &CardPool, lists: &[List]) -> String {
    let at: BTreeMap<&str, usize> = pool
        .lowered_ids()
        .enumerate()
        .map(|(i, s)| (s, i))
        .collect();
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for l in lists {
        let lines = l
            .main
            .iter()
            .map(|(c, n)| (c, *n))
            .chain(l.commanders.iter().map(|c| (c, 0)));
        for (line, n) in lines {
            h = fnv(h, format!("{line}x{n}:").as_bytes());
            let card = pool
                .resolve(line)
                .and_then(|id| at.get(id))
                .and_then(|&i| pool.lowered(i));
            h = fnv(h, format!("{card:?};").as_bytes());
        }
        h = fnv(h, b"|");
    }
    format!("{h:016x}")
}

/// The `Expect` that spells outcome `got`, as source.
fn expect_src(got: &str) -> String {
    match got.split_once('(') {
        Some((k, n)) => format!("Expect::{k}(\"{}\")", n.trim_end_matches(')')),
        None => format!("Expect::{got}"),
    }
}

/// The turn cap the sweep plays to (`gx-bench`'s `TURNS`).
const TURNS: u32 = 240;

/// What a replayed game must do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// It ends with no capacity stall.
    Ends,
    /// It stops on a capacity stall with this store pool exhausted, named as
    /// [`pools`] names it: the measured demand is real for the board.
    Full(&'static str),
    /// It stops on a capacity stall of this kind (`Staging` or `Record`)
    /// while every store pool has a free row: the buffer that ran out is one
    /// this test cannot read — a `Scratch` staging buffer, or a store pool
    /// holding rows the transition has staged but not yet flushed.
    Unseen(&'static str),
    /// It stops because a `derived` view's own pool ran out, which is not in
    /// the store: the view's name.
    View(&'static str),
}

/// One game: the sweep's policy, seat order and seed, and what it does.
struct Case {
    policy: Policy,
    order: &'static str,
    seed: u64,
    expect: Expect,
}

fn policy_name(p: Policy) -> &'static str {
    match p {
        Policy::Commander => "commander",
        Policy::Uniform => "uniform",
        Policy::Poc => "poc",
    }
}

/// The five games #1994 names: two Commander, three uniform.
const NAMED: [Case; 5] = [
    Case {
        policy: Policy::Commander,
        order: "3012",
        seed: 2133,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Commander,
        order: "3012",
        seed: 2585,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "3012",
        seed: 98,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "2301",
        seed: 302,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "2301",
        seed: 725,
        expect: Expect::Ends,
    },
];

/// The sweep's other stalls (uniform policy, `runs/m1-soak.toml`'s decks): the
/// #1994 cases, which end on pool `2b2903a4` (the eight subtype cells, the
/// windowed dependency trial and card changes), and one game per cause of the
/// token-swarm stall that stays a declared, counted limit (D-CAP-1994b; 01
/// "Failure modes"): no free slot, a full combat table, a full staging buffer.
const FOUND: [Case; 9] = [
    Case {
        policy: Policy::Uniform,
        order: "3012",
        seed: 1052,
        expect: Expect::Full("slots"),
    },
    Case {
        policy: Policy::Uniform,
        order: "0123",
        seed: 435,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "2301",
        seed: 2404,
        expect: Expect::Full("combatants"),
    },
    Case {
        policy: Policy::Uniform,
        order: "3012",
        seed: 1025,
        expect: Expect::Unseen("Staging"),
    },
    Case {
        policy: Policy::Uniform,
        order: "0123",
        seed: 2140,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "0123",
        seed: 95,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "2301",
        seed: 1620,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "3012",
        seed: 666,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "2301",
        seed: 1085,
        expect: Expect::Ends,
    },
];

/// Every repro file (`stall_repro/blob.rs`) and the outcome its replay
/// must give. A file is named for the seed game it was cut from and the
/// first eight digits of the [`POOL`] it was recorded on; the recorder
/// (module doc) writes one per stalling seed case. A file outlives its seed.
/// Re-recorded under #1994's 72-byte LKI rows, which no older file decodes.
const BLOBS: [(&str, &[u8], Expect); 3] = [
    blob!("uniform-3012-1052-2b2903a4", Expect::Full("slots")),
    blob!("uniform-2301-2404-2b2903a4", Expect::Full("combatants")),
    blob!("uniform-3012-1025-2b2903a4", Expect::Unseen("Staging")),
];

/// A case's repro file name, less `.blob`.
fn stem(c: &Case) -> String {
    format!("{}-{}-{}", policy_name(c.policy), c.order, c.seed)
}

/// A case's name in the test's lines.
fn case_name(c: &Case) -> String {
    format!(
        "{} order {} seed {}",
        policy_name(c.policy),
        c.order,
        c.seed
    )
}

/// `e` as [`Report::outcome`] spells it.
fn want(e: Expect) -> String {
    match e {
        Expect::Ends => "Ends".to_owned(),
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
        let Some((what, need, _)) = self.stall.as_deref().and_then(capacity_of) else {
            return "Ends".to_owned();
        };
        if what == "View" {
            return format!("View({})", view_name(need));
        }
        match self.full() {
            Some(name) => format!("Full({name})"),
            None => format!("Unseen({what})"),
        }
    }
}

/// The store at the decision before a stall, as [`blob::Repro`] needs it:
/// the blob, the decision (seat, kind byte, list length) and its answer.
struct Cut {
    blob: Vec<u8>,
    decision: (u8, u8, u16),
    /// Its index, or why it has none ([`cut::cut_of`]).
    index: Result<u16, String>,
}

/// Replays `c`, measuring every pool at each decision; with `cut`, also
/// keeps the store at decision `cut` (counted from 0) and its answer.
fn replay(cards: &CardPool, lists: &[List], c: &Case, cut: Option<u64>) -> (Report, Option<Cut>) {
    use gx_blob::StoreCodec;
    let (mut w, mut d) = seat(cards, lists, c.seed, c.policy).expect("a seated game");
    let mut high: Vec<usize> = pools(w.store()).iter().map(|p| p.live).collect();
    let mut end = String::new();
    let mut stall = None;
    let mut kept = None;
    while w.stats.turns <= TURNS {
        for (h, p) in high.iter_mut().zip(pools(w.store())) {
            *h = (*h).max(p.live);
        }
        let at_cut = cut == Some(w.stats.decisions);
        let mut posed = ([0u32; 512], 0usize);
        let mut blob = Vec::new();
        if at_cut {
            blob = vec![0u8; <Store as StoreCodec>::MAX_BYTES];
            let n = w.store().encode(&mut blob).expect("the store encodes");
            blob.truncate(n);
            posed.1 = w.posed(&d, &mut posed.0).3;
        }
        let o = w.play_j::<Full>(&d);
        if at_cut {
            let decision = (d.seat, d.kind as u8, d.count);
            let index = cut::cut_of(&posed.0[..posed.1], w.stats.chosen);
            kept = Some(Cut {
                blob,
                decision,
                index,
            });
        }
        match o {
            Ok(Outcome::Decision(next)) => d = next,
            Ok(Outcome::Over) => {
                end = "ended".to_owned();
                break;
            }
            Ok(other) => {
                end = format!("{other:?}");
                break;
            }
            Err(e) => {
                stall = Some(e.what);
                end = "capacity stall".to_owned();
                break;
            }
        }
    }
    if end.is_empty() {
        end = "turn cap".to_owned();
    }
    let (turns, decisions) = (w.stats.turns, w.stats.decisions);
    let r = report_of(
        w.store(),
        &w.real.names,
        (turns, decisions),
        end,
        stall,
        high,
    );
    (r, kept)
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
    // Every seed case that stalls has its repro file.
    for c in NAMED
        .iter()
        .chain(&FOUND)
        .filter(|c| c.expect != Expect::Ends)
    {
        let pre = format!("{}-", stem(c));
        if !BLOBS
            .iter()
            .any(|(s, _, e)| s.starts_with(&pre) && *e == c.expect)
        {
            bad.push(format!("{}: no repro file {pre}*.blob", case_name(c)));
        }
    }
    for &(stem, file, expect) in BLOBS.iter().chain(&view_stalls::BLOBS) {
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
        bad.push(format!(
            "a repro moved or no longer reads: re-record: {}",
            blob::RECORD
        ));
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
    // A view stall spells its view, as `Report::outcome` does.
    assert_eq!(want(Expect::View("chars")), "View(chars)");
    let file = BLOBS[0].1;
    let r = blob::read(file).expect("the recorded file reads");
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

#[test]
#[ignore = "plays every case from its seed over the live card pool: the recorder (module doc)"]
fn the_sweeps_seeds_replay() {
    let rf = play::RunFile::parse(Path::new("runs/m1-soak.toml"), M1_SOAK, play::policies())
        .expect("a run file");
    let prep = match play::prepare(&rf.run, &ids) {
        Ok(p) => p,
        Err(play::PrepError::Absent) => {
            println!("stall_repro: SKIP: card data is absent");
            return;
        }
        Err(e) => panic!("{e:?}"),
    };
    let orders = play::runfile::Orders::Cyclic.list();
    let record = std::env::var_os("STALL_RECORD").is_some();
    let now = fingerprint(&prep.pool, &prep.lists);
    if record {
        println!("POOL: {now}");
    } else if now != POOL {
        println!(
            "stall_repro: POOL CHANGED recorded={POOL} now={now}; re-record: {}",
            blob::RECORD
        );
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stall_repro");
    let mut bad = Vec::new();
    for c in NAMED.iter().chain(&FOUND) {
        let order = orders
            .iter()
            .find(|o| play::runfile::order_name(o) == c.order)
            .expect("a cyclic order");
        let four: Vec<List> = order
            .iter()
            .map(|&k| prep.lists[usize::from(k)].clone())
            .collect();
        let (r, _) = replay(&prep.pool, &four, c, None);
        r.print(&case_name(c));
        let got = r.outcome();
        let name = case_name(c);
        // The game is deterministic: a second run of the seed must agree.
        // Recording, it keeps the store at the stalling decision.
        let cut = (record && r.stall.is_some()).then_some(r.decisions);
        let (again, kept) = replay(&prep.pool, &four, c, cut);
        if again.outcome() != got || again.decisions != r.decisions || again.end != r.end {
            bad.push(format!(
                "{name}: two runs differ ({got}, {})",
                again.outcome()
            ));
        }
        // A game must end or stall on a capacity; anything else is not a stall record.
        if r.end != "ended" && r.end != "capacity stall" {
            bad.push(format!("{name}: {} (neither ends nor stalls)", r.end));
        }
        if record {
            if let Some(k) = kept {
                if let Err(u) = &k.index {
                    println!("expect: {name}: {u} (no blob written)");
                    continue;
                }
                let ids = blob::card_ids(&prep.pool, &four);
                let file = blob::write(&blob::Repro {
                    ir: gx_front::ir::IR_VERSION,
                    decision: k.decision,
                    index: k.index.unwrap_or(0),
                    ids,
                    blob: k.blob,
                });
                let path = dir.join(format!("{}-{}.blob", stem(c), &now[..8]));
                std::fs::write(&path, file).expect("the repro file is written");
                println!("wrote {}", path.display());
            }
            println!("expect: {name}: {}", expect_src(&got));
            continue;
        }
        // The outcome must match exactly, under any pool.
        if got != want(c.expect) {
            bad.push(format!("{name}: {got}, wanted {}", want(c.expect)));
        }
    }
    if !bad.is_empty() {
        bad.push(format!(
            "an outcome moved: re-record with `{}` and paste the POOL and `expect:` lines; a card \
             change that moves a recorded game re-records in its own PR",
            blob::RECORD
        ));
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// Seats `four`'s four decks at `seed` under `policy`: the seating
/// `examples/play`'s `Table` builds, but with the world kept here, so the
/// store can be read at every decision.
fn seat(
    cards: &CardPool,
    four: &[List],
    seed: u64,
    policy: Policy,
) -> Result<(RealWorld, Decision), String> {
    let l =
        link::link(cards, four).map_err(|r| format!("link refused: {} cards", r.cards.len()))?;
    if let Some(k) = l.commanders.iter().position(|c| c.len() > 1) {
        return Err(format!("seat {k}: two commanders are not supported"));
    }
    let cmdr = |k: usize| l.commanders.get(k).and_then(|c| c.first()).copied();
    let libraries: [Vec<u16>; 4] =
        core::array::from_fn(|k| l.decks.get(k).cloned().unwrap_or_default());
    let commanders: [Option<u16>; 4] = core::array::from_fn(cmdr);
    let colours = core::array::from_fn(|k| {
        cmdr(k)
            .and_then(|c| l.facts.get(usize::from(c)))
            .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
    });
    let real = Real {
        lowerable: l.book.len(),
        decks: libraries.clone(),
        names: l.names,
        colours,
        spells: [SPELLS; 4],
        facts: l.facts,
        book: l.book,
    };
    let seating = Seating {
        libraries,
        commanders,
        seed,
        commander: true,
        options: Options::DEFAULT,
        policy,
        record: true,
    };
    Reach::replay_next(false);
    RealWorld::seat(real, seating).map_err(|e| format!("seat: {e:?}"))
}
