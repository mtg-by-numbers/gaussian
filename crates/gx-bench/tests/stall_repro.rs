//! #1994: the capacity stalls the 32-core scaling sweep found, replayed one
//! game at a time.
//!
//! The sweep (`docs/reports/scaling-32.md`) plays `runs/m1-soak.toml`'s four
//! Commander decks (001, 002, 004, 005, cyclic orders, stand-ins) and stops a
//! game at its first capacity stall. A stall is the same at every worker
//! count, so each one is a property of its (policy, seat order, seed). This
//! test replays those games and, at the stall, prints every store pool with
//! its size, how full it got over the game, and — for the pool that ran out —
//! what was in it.
//!
//! A recorded stall holds only for the card pool it was recorded on:
//! [`POOL`] fingerprints the four decks' linked cards. While the pool's
//! fingerprint is [`POOL`], every game must match its recorded outcome
//! exactly. When a card PR changes the pool, a game whose outcome differs
//! prints `stall_repro: DRIFT` and passes, and one line `stall_repro: POOL
//! CHANGED` names both fingerprints; a panic, a game that neither ends nor
//! stalls, or two runs of one seed that differ still fail. To re-record
//! (at main, in its own PR): `STALL_RECORD=1 cargo test --release -p gx-bench
//! --test stall_repro -- --nocapture`, then paste the `POOL` line and each
//! `expect:` line the run prints into this file.
//!
//! It asserts what each game runs out of. A game that now ends without a stall
//! is reported as drift, not failed: card-pool changes (a stand-in replaced by a
//! newly compiled card) change the game a seed plays, and made every card PR red
//! (12-04, #2065). Every cause is a capacity at its
//! size: a store layout — the locked-set pool (`06-locked-set.toml`), the slot
//! table and the combatant rows (`crates/gx-state/src/store.rs`) — a
//! `derived` pool (`store-map.toml`) or a `Scratch` staging buffer
//! (`scratch.rs`), so resizing one needs the owner's sign-off; `.agy-pr.md`
//! has the measured demand, what filled it and what a raise would cost.

gx_alloc::install!();

#[path = "../examples/play/mod.rs"]
mod play;

use std::collections::BTreeMap;
use std::path::Path;

use gx_bench::real::Real;
use gx_bench::real_cmdr::link::{self, List, Pool as CardPool};
use gx_bench::real_cmdr::{Reach, SPELLS};
use gx_bench::transition::n4::{Policy, RealWorld, Seating};
use gx_core::control::{Decision, Outcome, game::Options};
use gx_state::event::emit::{ce_scope, combat_at};
use gx_state::journal::Full;
use gx_state::store::n4::{self, Store};
use gx_state::zone;
use gx_view::derive::ViewId;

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
const POOL: &str = "1d6be8b1b51cd840";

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
    // No recorded seed stalls this way on the current pool; a re-record may again.
    #[allow(dead_code)]
    Unseen(&'static str),
    /// It stops because a `derived` view's own pool ran out, which is not in
    /// the store: the view's name.
    // No recorded seed stalls this way on the current pool; a re-record may again.
    #[allow(dead_code)]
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
        expect: Expect::Full("locked sets"),
    },
    Case {
        policy: Policy::Commander,
        order: "3012",
        seed: 2585,
        expect: Expect::Full("locked sets"),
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

/// The sweep's other stalls on main `144e4cec85` (uniform policy, seeds 1 to
/// 2,500 of `runs/m1-soak.toml`): one game per cause. The rest of each kind
/// are counted in `.agy-pr.md`.
const FOUND: [Case; 5] = [
    Case {
        policy: Policy::Uniform,
        order: "0123",
        seed: 413,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "0123",
        seed: 435,
        expect: Expect::Full("slots"),
    },
    Case {
        policy: Policy::Uniform,
        order: "0123",
        seed: 772,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "0123",
        seed: 2319,
        expect: Expect::Ends,
    },
    Case {
        policy: Policy::Uniform,
        order: "0123",
        seed: 2140,
        expect: Expect::Ends,
    },
];

/// One store buffer: its name, its size in rows, and its live rows.
struct Buf {
    name: &'static str,
    size: usize,
    live: usize,
}

/// Live rows of a pool: its `rows` less the set bits of its free mask.
fn live(free: &[u32], rows: usize) -> usize {
    (0..rows)
        .filter(|i| !free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0))
        .count()
}

/// A buffer of `rows` rows with a free mask.
fn buf(name: &'static str, rows: usize, free: &[u32]) -> Buf {
    Buf {
        name,
        size: rows,
        live: live(free, rows),
    }
}

/// The combat table's rows in use: the header's `n_combatants`, which holds
/// the count of rows written (0 for none).
fn combat_rows(g: &Store) -> usize {
    let at = combat_at::N_COMBATANTS;
    let raw = match g.combat.get(at..at + 2) {
        Some(&[lo, hi]) => u16::from_le_bytes([lo, hi]),
        _ => 0,
    };
    usize::from(raw).min(g.combatants.len())
}

/// Every pool of the four-seat store, and the slot table.
fn pools(g: &Store) -> Vec<Buf> {
    vec![
        Buf {
            name: "slots",
            size: g.slots.len(),
            live: g.slots.iter().filter(|s| s.zone != zone::NONE).count(),
        },
        Buf {
            name: "slots (bitmap)",
            size: g.slots.len(),
            live: live(&g.free, g.slots.len()),
        },
        buf("ce records", g.ce.len(), &g.ce_free),
        buf("locked sets", g.locked.len(), &g.locked_free),
        buf("pending triggers", g.pending.len(), &g.pending_free),
        buf("delayed triggers", g.delayed.len(), &g.delayed_free),
        buf("trigger records", g.trig_records.len(), &g.trig_free),
        buf("shields", g.shields.len(), &g.shields_free),
        buf("lki records", g.lki.len(), &g.lki_free),
        buf("targets", g.targets.len(), &g.targets_free),
        buf("choices", g.choices.len(), &g.choices_free),
        buf("links", g.links.len(), &g.links_free),
        buf("patches", g.patches.len(), &g.patches_free),
        buf("piles", g.piles.len(), &g.piles_free),
        buf("counter spill", g.counter_spill.len(), &g.counter_free),
        Buf {
            name: "combatants",
            size: g.combatants.len(),
            live: combat_rows(g),
        },
    ]
}

fn dur_name(k: u8) -> &'static str {
    match k {
        0 => "indefinite",
        1 => "end-of-turn",
        2 => "until-step",
        3 => "while-on-battlefield",
        4 => "while-controlled",
        5 => "until-your-next-turn",
        6 => "end-of-combat",
        _ => "unknown",
    }
}

/// What filled `name`: the card that made each live row (`names[card - 1]`),
/// its zone or its role.
fn holders(name: &str, g: &Store, names: &[String]) -> String {
    let card = |r: u32| {
        gx_state::store::resolve(&g.slots, gx_state::store::ObjRef::from_u32(r))
            .and_then(|i| g.slots.get(usize::from(i)))
            .map(|s| s.card)
            .and_then(|c| names.get(usize::from(c).checked_sub(1)?))
            .cloned()
            .unwrap_or_else(|| "gone".to_owned())
    };
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    let mut add = |k: String| *tally.entry(k).or_default() += 1;
    match name {
        "slots" => {
            for s in g.slots.iter() {
                if s.zone == zone::NONE {
                    continue;
                }
                let token = if s.status & zone::status::TOKEN != 0 {
                    " token"
                } else {
                    ""
                };
                add(format!("{:?}{token}", zone::kind(s.zone, n4::N)));
            }
        }
        "ce records" => {
            for (k, r) in g.ce.iter().enumerate() {
                if !row_free(&g.ce_free, k) {
                    add(format!("{} ({})", card(r.src), dur_name(r.dur_kind)));
                }
            }
        }
        "locked sets" => {
            for (k, r) in g.ce.iter().enumerate() {
                if ce_scope::set(r.scope).is_some() && !row_free(&g.ce_free, k) {
                    add(card(r.src));
                }
            }
        }
        "pending triggers" => {
            for (k, p) in g.pending.iter().enumerate() {
                if !row_free(&g.pending_free, k) {
                    add(card(p.source));
                }
            }
        }
        "combatants" => {
            for c in g.combatants.iter().take(combat_rows(g)) {
                add(match c.flags & 0b11 {
                    1 => "attacker",
                    2 => "blocker",
                    3 => "attacked permanent",
                    _ => "none",
                }
                .to_owned());
            }
        }
        _ => add("not readable from the test".to_owned()),
    }
    format!("{tally:?}")
}

fn row_free(free: &[u32], k: usize) -> bool {
    free.get(k / 32).is_some_and(|w| w & (1 << (k % 32)) != 0)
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
    fn print(&self, c: &Case) {
        println!(
            "{} order {} seed {}: {} turns, {} decisions, {}",
            policy_name(c.policy),
            c.order,
            c.seed,
            self.turns,
            self.decisions,
            self.end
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

/// The capacity and its numbers from a stall's debug text:
/// `Stall(CapacityExceeded { what: Staging, need: 1, free: 0 })`.
fn capacity_of(msg: &str) -> Option<(String, u32, u32)> {
    fn field<'a>(msg: &'a str, key: &str) -> Option<&'a str> {
        let at = msg.find(key)? + key.len();
        let rest = &msg[at..];
        let end = rest.find([',', '}']).unwrap_or(rest.len());
        Some(rest[..end].trim())
    }
    Some((
        field(msg, "what: ")?.to_owned(),
        field(msg, "need: ")?.parse().ok()?,
        field(msg, "free: ")?.parse().ok()?,
    ))
}

/// The name of `derived` view `id`.
fn view_name(id: u32) -> String {
    match ViewId::ALL.get(id as usize) {
        Some(v) => format!("{v:?}").to_lowercase(),
        None => format!("view {id}"),
    }
}

/// Replays `c`, measuring every pool at each decision.
fn replay(cards: &CardPool, lists: &[List], c: &Case) -> Report {
    let (mut w, mut d) = seat(cards, lists, c.seed, c.policy).expect("a seated game");
    let mut high: Vec<usize> = pools(w.store()).iter().map(|p| p.live).collect();
    let mut end = String::new();
    let mut stall = None;
    while w.stats.turns <= TURNS {
        for (h, p) in high.iter_mut().zip(pools(w.store())) {
            *h = (*h).max(p.live);
        }
        match w.play_j::<Full>(&d) {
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
    let now = pools(w.store());
    let filled_by = match stall.as_deref().and_then(capacity_of) {
        None => String::new(),
        Some((what, need, _)) if what == "View" => {
            format!("the {} view's pool, in derived", view_name(need))
        }
        Some(_) => match now.iter().find(|p| p.live == p.size) {
            Some(p) => format!("{}: {}", p.name, holders(p.name, w.store(), &w.real.names)),
            None => {
                "no store pool: a Scratch staging buffer or a pool full of staged rows".to_owned()
            }
        },
    };
    let (turns, decisions) = (w.stats.turns, w.stats.decisions);
    Report {
        turns,
        decisions,
        end,
        stall,
        pools: now
            .iter()
            .zip(high)
            .map(|(p, h)| (p.name, p.size, p.live, h))
            .collect(),
        filled_by,
    }
}

#[test]
fn the_sweeps_capacity_stalls_replay() {
    let rf = play::RunFile::parse(Path::new("runs/m1-soak.toml"), M1_SOAK, play::POLICIES)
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
    let same = now == POOL;
    if record {
        println!("POOL: {now}");
    } else if !same {
        println!(
            "stall_repro: POOL CHANGED recorded={POOL} now={now}; re-record with \
             STALL_RECORD=1 cargo test --release -p gx-bench --test stall_repro -- --nocapture"
        );
    }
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
        let r = replay(&prep.pool, &four, c);
        r.print(c);
        let got = r.outcome();
        let name = format!(
            "{} order {} seed {}",
            policy_name(c.policy),
            c.order,
            c.seed
        );
        // The game is deterministic: a second run of the seed must agree.
        let again = replay(&prep.pool, &four, c);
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
            println!("expect: {name}: {}", expect_src(&got));
            continue;
        }
        let want = match c.expect {
            Expect::Ends => "Ends".to_owned(),
            Expect::Full(n) => format!("Full({n})"),
            Expect::Unseen(n) => format!("Unseen({n})"),
            Expect::View(n) => format!("View({n})"),
        };
        // Under the recorded pool the outcome must match exactly. Under another pool
        // (a card PR compiled a card, so the seed plays a different game) a differing
        // outcome is drift, not a failure.
        if got != want {
            if same {
                bad.push(format!("{name}: {got}, wanted {want}"));
            } else {
                println!("stall_repro: DRIFT {name}: now {got}, wanted {want}");
            }
        }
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
