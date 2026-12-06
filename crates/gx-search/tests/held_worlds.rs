//! `held_worlds`: S2's held-world layers over the real four-seat Commander
//! roots of `tests/tree/roots.rs` (shared with `tests/tree.rs`), in their own
//! target so no target passes the test-time gate:
//! - (a) `Config::world_seeds` at `worlds = 0` is main: the world index is the
//!   simulation's, so every `Outcome` and every tree is the same with the key
//!   on and off;
//! - the control: at held worlds, world seeds change play under a walk whose
//!   answers draw (`Tally`), so the key is not a no-op where it matters.
//!
//! Every test takes [`GATE`] for reading, as in `tests/tree.rs`.

gx_alloc::install!();

// `tests/tree.rs` reads the whole fixture; this target reads part of it.
#[allow(dead_code)]
#[path = "tree/roots.rs"]
mod roots;

use std::sync::RwLock;

use gx_encode::{Pending, SeatView};
use gx_policy::draw::draw;
use gx_policy::seed::tag;
use gx_policy::{Ctx, Info, Policy, Tier};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::Searcher;

/// Read by every run; kept so later tests that read the allocation counters
/// can take it for writing.
static GATE: RwLock<()> = RwLock::new(());

/// The decision seed every test searches at.
const SEED: u64 = 0x5eed_12b2;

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

/// `cfg` with held worlds and world seeds.
fn held(cfg: Config, worlds: u32) -> Config {
    Config {
        sims: SIMS,
        worlds,
        world_seeds: true,
        ..cfg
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

/// The fixture, leaked so a searcher factory can borrow its program for the
/// test's whole life.
fn fixture() -> Option<&'static roots::Fixture> {
    roots::build().map(|fx| &*Box::leak(Box::new(fx)))
}

#[test]
fn world_seeds_at_zero_worlds_is_main() {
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
        assert_eq!(tree_rows(&a), tree_rows(&b), "root {i}: the tree");
    }
}

#[test]
fn world_seeds_change_play_at_held_worlds() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = fixture() else {
        return;
    };
    let mut a = Searcher::with_policy(fx.program(), Tally::default());
    let mut b = Searcher::with_policy(fx.program(), Tally::default());
    let cfg = held(Config::DEFAULT, 3);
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
