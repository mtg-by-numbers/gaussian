//! `held_worlds`: S2's world seeds and resume over the real four-seat Commander
//! roots of `tests/tree/roots.rs` (shared with `tests/tree.rs`), in their own
//! target so no target passes the test-time gate:
//! - (a) `Config::world_seeds` at `worlds = 0` is main: the world index is the
//!   simulation's, so every `Outcome` is the same with the key on and off;
//! - (c) resume (`Config::node_cache`) under held worlds and world seeds gives
//!   the same tree, node by node and edge by edge, and the same `Outcome`
//!   but for the counters of work done, as the same search without it: with
//!   the heuristic and the `hbot` walk, a pool too small for the search, the
//!   transposition table, payment plans, skipped passes, siblings off,
//!   widening, opponents off, a turn settle and a short walk cap; and with a
//!   control walk (`Tally`) whose answers read its memory and its seed at
//!   every decision, where losing either would show;
//! - the control: world seeds change play at held worlds;
//! - resume without world seeds or held worlds is refused (`resume_unarmed`)
//!   and plays as without it;
//! - a pool smaller than the search replaces snapshots and stays exact;
//! - the pool allocates only when a search starts, inside `search.fork`.
//!
//! Every test takes [`GATE`] for reading; the allocation test takes it for
//! writing, because the scope counters it reads are process-wide.

gx_alloc::install!();

// `tests/tree.rs` reads the whole fixture; this target reads part of it.
#[allow(dead_code)]
#[path = "tree/roots.rs"]
mod roots;

use std::sync::RwLock;

use gx_alloc::check::{self, lookup};
use gx_encode::facts::CardFacts;
use gx_encode::{Pending, SeatView};
use gx_policy::draw::draw;
use gx_policy::seed::tag;
use gx_policy::{Ctx, Hbot, Info, Policy, Tier, WithFacts};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::{Outcome, Searcher};

/// The decision seed every test searches at.
const SEED: u64 = 0x5eed_12b2;

/// Serialises the allocation test against every other run.
static GATE: RwLock<()> = RwLock::new(());

/// Simulations per search: enough for paths three and four edges deep.
const SIMS: u32 = 48;

/// A control walk policy whose every answer reads both its memory and its
/// seed: the decisions it has answered since `reset`, plus a draw. A resume
/// that lost a policy's memory, a counter or the seed shows up with it, where
/// the heuristic and `hbot` (one tie draw, little memory) may hide it.
#[derive(Clone, Copy, Debug, Default)]
struct Tally {
    n: u32,
}

static TALLY: Info = Info {
    name: "tally",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: false,
    memory_bytes: 4,
};

impl Policy for Tally {
    fn info(&self) -> &'static Info {
        &TALLY
    }

    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.n = 0;
    }

    fn choose(&mut self, _v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        let n = u32::try_from(p.codes.len()).unwrap_or(u32::MAX).max(1);
        self.n = self.n.wrapping_add(1);
        // Mostly the first code (a pass), so walks end; the memory and the
        // draw pick the rest.
        let i = if self.n.is_multiple_of(3) {
            draw(cx, tag::RANDOM, n)
        } else {
            0
        };
        u16::try_from(i).unwrap_or(0)
    }
}

/// `cfg` with held worlds, world seeds and `node_cache` slots.
fn held(cfg: Config, worlds: u32, node_cache: u16) -> Config {
    Config {
        sims: SIMS,
        worlds,
        world_seeds: true,
        node_cache,
        ..cfg
    }
}

/// `o` without the counters of work done, which resume lowers by design.
fn result(o: &Outcome) -> Outcome {
    Outcome {
        decisions: 0,
        replayed: 0,
        turns: 0,
        cut: 0,
        raw_keyed: 0,
        skipped: 0,
        macro_failed: 0,
        plan_short: 0,
        plan_float: 0,
        plan_exact: 0,
        resumed: 0,
        snapshots: 0,
        restores: 0,
        resume_full: 0,
        slots_replaced: 0,
        root_starts: 0,
        ..*o
    }
}

/// Every node and edge of the last run's tree: its fields, value sum and
/// children.
fn tree_rows<P: Policy + Clone>(s: &Searcher<'_, P>) -> Vec<String> {
    let t = s.tree();
    let mut rows = Vec::new();
    for i in 0..t.len() {
        rows.push(format!("n{i} {:?} {:?}", t.node(i), t.sum(i)));
        for e in t.edges_of(i) {
            let c: Vec<u32> = t.children(e).collect();
            rows.push(format!("  e{e} {:?} {c:?}", t.edge(e)));
        }
    }
    rows
}

/// Runs `cfg` at every root with resume off (`node_cache: 0`) and on, in two
/// searchers built by `make`, and checks the outcomes and trees agree. Returns
/// the edges resumed over every root.
fn same_with_resume<P: Policy + Clone>(
    fx: &roots::Fixture,
    make: &dyn Fn() -> Searcher<'static, P>,
    cfg: Config,
    what: &str,
) -> u64 {
    let off_cfg = Config {
        node_cache: 0,
        ..cfg
    };
    let mut off = make();
    let mut on = make();
    let mut resumed = 0;
    for (i, r) in fx.all().enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let cx = SearchCtx { seed: SEED };
        let a = off.run(&root, &cx, &off_cfg, &mut Never);
        let b = on.run(&root, &cx, &cfg, &mut Never);
        assert!(!b.resume_unarmed, "{what}: root {i}: resume unarmed");
        assert_eq!(
            result(&a),
            result(&b),
            "{what}: root {i} ({}): resume changed the outcome",
            r.label
        );
        assert_eq!(
            tree_rows(&off),
            tree_rows(&on),
            "{what}: root {i} ({}): resume changed the tree",
            r.label
        );
        assert!(
            b.decisions <= a.decisions,
            "{what}: root {i}: resume walked more ({} > {})",
            b.decisions,
            a.decisions
        );
        resumed += b.resumed;
    }
    resumed
}

/// The fixture, leaked so a searcher factory can borrow its program for the
/// test's whole life.
fn fixture() -> Option<&'static roots::Fixture> {
    roots::build().map(|fx| &*Box::leak(Box::new(fx)))
}

#[test]
fn world_seeds_at_zero_worlds_is_main() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let mut a = Searcher::new(fx.program());
    let mut b = Searcher::new(fx.program());
    let cfg = Config {
        sims: SIMS,
        ..Config::DEFAULT
    };
    let seeded = Config {
        world_seeds: true,
        ..cfg
    };
    for (i, r) in fx.all().enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let cx = SearchCtx { seed: SEED };
        let one = a.run(&root, &cx, &cfg, &mut Never);
        let two = b.run(&root, &cx, &seeded, &mut Never);
        assert_eq!(one, two, "root {i} ({}): world seeds at 0 worlds", r.label);
        assert_eq!((one.slots_replaced, one.root_starts), (0, 0), "root {i}");
        assert_eq!(tree_rows(&a), tree_rows(&b), "root {i}: the tree");
    }
}

#[test]
fn resume_is_exact_under_the_heuristic_walk() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let make = || Searcher::new(fx.program());
    let mut resumed = 0;
    for worlds in [1, 3, 8] {
        for n in [2, 256] {
            let cfg = held(Config::DEFAULT, worlds, n);
            resumed += same_with_resume(fx, &make, cfg, &format!("worlds {worlds}, cache {n}"));
        }
    }
    assert!(resumed > 0, "no simulation resumed");
}

#[test]
fn resume_is_exact_under_the_hbot_walk() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let cards = u16::try_from(fx.cmdr.book.len()).expect("a program of cards");
    let facts: &'static CardFacts = Box::leak(Box::new(CardFacts::build(&fx.cmdr.book, cards)));
    let make = || Searcher::with_policy(fx.program(), WithFacts::new(Hbot::new(), facts));
    let mut resumed = 0;
    for worlds in [2, 8] {
        let cfg = held(Config::DEFAULT, worlds, 256);
        resumed += same_with_resume(fx, &make, cfg, &format!("hbot, worlds {worlds}"));
    }
    assert!(resumed > 0, "no simulation resumed");
}

#[test]
fn resume_is_exact_under_a_walk_with_memory_and_draws() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let make = || Searcher::with_policy(fx.program(), Tally::default());
    let mut resumed = 0;
    for (worlds, cap) in [(1, 256), (3, 256), (8, 256), (3, 8)] {
        for walk_cap in [256, 12] {
            let cfg = held(
                Config {
                    walk_cap,
                    ..Config::DEFAULT
                },
                worlds,
                cap,
            );
            resumed += same_with_resume(
                fx,
                &make,
                cfg,
                &format!("tally, worlds {worlds}, cache {cap}, walk {walk_cap}"),
            );
        }
    }
    assert!(resumed > 0, "no simulation resumed");
}

/// A pool smaller than the search replaces its least-visited childless
/// snapshots (more saves than slots, at one world and shared over three), and
/// the search stays the same tree as without resume.
#[test]
fn a_full_pool_replaces_and_stays_exact() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let mut off = Searcher::new(fx.program());
    let mut on = Searcher::new(fx.program());
    for (worlds, cap) in [(1u32, 4u16), (3, 6)] {
        let cfg = Config {
            sims: 96,
            stop_early: false,
            ..held(Config::DEFAULT, worlds, cap)
        };
        let off_cfg = Config {
            node_cache: 0,
            ..cfg
        };
        let (mut resumed, mut saved, mut replaced) = (0, 0, 0);
        for (i, r) in fx.all().enumerate() {
            let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
            let cx = SearchCtx { seed: SEED };
            let a = off.run(&root, &cx, &off_cfg, &mut Never);
            let b = on.run(&root, &cx, &cfg, &mut Never);
            assert_eq!(
                result(&a),
                result(&b),
                "worlds {worlds}: root {i}: the outcome"
            );
            assert_eq!(
                tree_rows(&off),
                tree_rows(&on),
                "worlds {worlds}: root {i}: the tree"
            );
            resumed += b.resumed;
            saved = saved.max(b.snapshots);
            replaced += b.slots_replaced;
            assert!(b.root_starts > 0, "worlds {worlds}: root {i}: no root start");
        }
        assert!(replaced > 0, "worlds {worlds}: no slot was replaced");
        assert!(resumed > 0, "worlds {worlds}: no simulation resumed");
        assert!(
            saved > u32::from(cap),
            "worlds {worlds}: no root saved more than its {cap} slots ({saved})"
        );
    }
}

/// The control for the seed: with held worlds, per-simulation seeds and world
/// seeds play differently somewhere, so resume's need for world seeds is real
/// (with the heuristic or `hbot` walk a root may have no tie to draw).
#[test]
fn resume_is_exact_under_the_knobs() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let plain = || Searcher::new(fx.program());
    let with_tt = || {
        let mut s = Searcher::new(fx.program());
        s.tt_reserve(4096);
        s
    };
    let knobs = [
        (
            "tt",
            Config {
                tt: true,
                ..Config::DEFAULT
            },
        ),
        (
            "pay3",
            Config {
                payment_plans: 3,
                ..Config::DEFAULT
            },
        ),
        (
            "skip",
            Config {
                skip_pass: true,
                ..Config::DEFAULT
            },
        ),
        (
            "single child",
            Config {
                diverge_siblings: false,
                ..Config::DEFAULT
            },
        ),
        (
            "widen, no gap stop, opp0",
            Config {
                prior_top_k: 2,
                widen_visits: 2,
                stop_early: false,
                opponent_nodes: false,
                ..Config::DEFAULT
            },
        ),
        (
            "turn settle, walk 8",
            Config {
                leaf_settle: gx_search::sim::Settle::Turn,
                walk_cap: 8,
                ..Config::DEFAULT
            },
        ),
        (
            "opp2, no settle",
            Config {
                opponent_limit: 2,
                leaf_settle: gx_search::sim::Settle::None,
                ..Config::DEFAULT
            },
        ),
    ];
    for (what, k) in knobs {
        let cfg = held(k, 3, 256);
        if k.tt {
            same_with_resume(fx, &with_tt, cfg, what);
        } else {
            same_with_resume(fx, &plain, cfg, what);
        }
    }
}

#[test]
fn world_seeds_change_play_at_held_worlds() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let mut a = Searcher::with_policy(fx.program(), Tally::default());
    let mut b = Searcher::with_policy(fx.program(), Tally::default());
    let cfg = held(Config::DEFAULT, 3, 0);
    let per_sim = Config {
        world_seeds: false,
        ..cfg
    };
    let mut differ = 0;
    for r in fx.all() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let cx = SearchCtx { seed: SEED };
        let one = a.run(&root, &cx, &per_sim, &mut Never);
        let two = b.run(&root, &cx, &cfg, &mut Never);
        differ += usize::from(one != two);
    }
    assert!(differ > 0, "world seeds changed no root's search");
}

#[test]
fn resume_without_world_seeds_or_held_worlds_is_unarmed() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let r = &fx.roots[0];
    let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
    let cx = SearchCtx { seed: SEED };
    for cfg in [
        Config {
            world_seeds: false,
            ..held(Config::DEFAULT, 4, 64)
        },
        held(Config::DEFAULT, 0, 64),
    ] {
        let mut a = Searcher::new(fx.program());
        let mut b = Searcher::new(fx.program());
        let one = a.run(&root, &cx, &cfg, &mut Never);
        let two = b.run(
            &root,
            &cx,
            &Config {
                node_cache: 0,
                ..cfg
            },
            &mut Never,
        );
        assert!(one.resume_unarmed, "{cfg:?}: not flagged");
        assert_eq!(
            one.resumed + u64::from(one.snapshots),
            0,
            "{cfg:?}: resumed"
        );
        assert_eq!(
            Outcome {
                resume_unarmed: false,
                ..one
            },
            two,
            "{cfg:?}: an unarmed cache changed the search"
        );
    }
}

#[test]
fn the_pool_allocates_only_when_a_search_starts() {
    gx_alloc::alone!();
    let _g = GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let fork = lookup("search.fork");
    let cfg = held(Config::DEFAULT, 4, 64);
    let r = &fx.roots[0];
    let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
    let cx = SearchCtx { seed: SEED };
    let mut s = Searcher::new(fx.program());
    let fork0 = check::counters(fork);
    let armed = check::arm();
    let first = s.run(&root, &cx, &cfg, &mut Never);
    let unscoped = armed.disarm();
    let fork1 = check::counters(fork);
    assert_eq!(unscoped, 0, "the first run allocated outside a scope");
    assert!(fork1.0 > fork0.0, "the first run held nothing");
    assert!(
        first.snapshots > 0,
        "the first run saved nothing: {first:?}"
    );
    let armed = check::arm();
    let second = s.run(&root, &cx, &cfg, &mut Never);
    let unscoped = armed.disarm();
    assert_eq!(unscoped, 0, "the second run allocated outside a scope");
    assert_eq!(check::counters(fork), fork1, "the second run grew the pool");
    assert_eq!(first, second, "the reused pool changed the outcome");
}

/// `worlds` written from the keys arms the cache: held worlds, no
/// `world_seeds` written, the default `node_cache`.
#[test]
fn worlds_from_the_keys_arm_the_cache() {
    use gx_search::seat::keys::{set, Section::Search, Settings, Value};
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let mut s = Settings::DEFAULT;
    set(&mut s, Search, "worlds", &Value::Int(4)).unwrap();
    let on = Config {
        sims: SIMS,
        ..s.config
    };
    let off = Config {
        node_cache: 0,
        ..on
    };
    let (mut a, mut b) = (Searcher::new(fx.program()), Searcher::new(fx.program()));
    let r = &fx.roots[0];
    let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
    let cx = SearchCtx { seed: SEED };
    let one = a.run(&root, &cx, &on, &mut Never);
    let two = b.run(&root, &cx, &off, &mut Never);
    assert!(!one.resume_unarmed && one.resumed > 0, "{one:?}");
    assert_eq!(two.resumed, 0);
    assert_eq!(result(&one), result(&two));
    assert_eq!(tree_rows(&a), tree_rows(&b));
}

/// 1,024 slots, an 8-slot pool at 400 simulations (debug builds check every
/// refusal the per-world bound answers against the full scan) and a pool
/// raised past the old cap: the same tree as without resume.
#[test]
fn a_larger_pool_and_the_victim_bound_stay_exact() {
    gx_alloc::alone!();
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let make = || Searcher::new(fx.program());
    let mut resumed = 0;
    for (worlds, cap, sims) in [(4, 1024, SIMS), (4, 8, 400), (2, 8, 400), (1, 4096, SIMS)] {
        let cfg = Config {
            sims,
            stop_early: false,
            ..held(Config::DEFAULT, worlds, cap)
        };
        resumed += same_with_resume(fx, &make, cfg, &format!("worlds {worlds}, cache {cap}"));
    }
    assert!(resumed > 0, "no simulation resumed");
}

/// The default is 256 slots up to 5,000 simulations and 1,024 above; a
/// written 256 is the default's value; any other written count stands.
#[test]
fn the_pool_is_sized_by_the_budget() {
    let d = Config::DEFAULT;
    assert_eq!((d.snap_slots(5000), d.snap_slots(5001)), (256, 1024));
    let w = Config { node_cache: 256, ..d };
    assert_eq!((w.snap_slots(5000), w.snap_slots(5001)), (256, 1024));
    let s = Config { node_cache: 64, ..d };
    assert_eq!((s.snap_slots(5000), s.snap_slots(90_000)), (64, 64));
    let b = Config { node_cache: 4096, ..d };
    assert_eq!(b.snap_slots(90_000), 4096);
}

/// A second search at the same budget, with the pool past the old cap,
/// allocates nothing.
#[test]
fn a_second_search_with_a_large_pool_allocates_nothing() {
    gx_alloc::alone!();
    let _g = GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let fork = lookup("search.fork");
    let cfg = held(Config::DEFAULT, 4, 1024);
    let r = &fx.roots[0];
    let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
    let cx = SearchCtx { seed: SEED };
    let mut s = Searcher::new(fx.program());
    let first = s.run(&root, &cx, &cfg, &mut Never);
    let fork1 = check::counters(fork);
    let armed = check::arm();
    let second = s.run(&root, &cx, &cfg, &mut Never);
    assert_eq!(armed.disarm(), 0, "the second run allocated outside a scope");
    assert_eq!(check::counters(fork), fork1, "the second run grew the pool");
    assert_eq!(first, second);
}
