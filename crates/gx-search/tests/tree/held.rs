//! (n) held worlds: a search deals each of its `cfg.worlds` worlds once and
//! copies it after, the held copy plays exactly as a rebuilt world, and the
//! ring allocates only when a search starts.
//!
//! The counters are the measure: with `worlds: 8` a run of `sims` simulations
//! builds eight worlds (world 0 for the root point, seven in the first pass of
//! the tree's `j % worlds`) and copies the other `sims + 1 - 8` builds. A
//! searcher whose hold is switched off builds every world again, so the two
//! outcomes must agree bit for bit.

use gx_alloc::check::{self, lookup};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::Searcher;

use super::roots;

/// The cache is on by default, so a run at `worlds: 8` deals eight worlds.
#[test]
fn a_held_world_is_dealt_once() {
    gx_alloc::alone!();
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let r = &fx.roots[0];
    let cfg = Config {
        worlds: 8,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
    let o = s.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
    assert!(o.searched, "root 0 ({}): not searched: {o:?}", r.label);
    assert!(o.sims >= 8, "root 0 ({}): {o:?}", r.label);
    assert_eq!(
        s.world().redeals(),
        8,
        "root 0 ({}): a world was redealt more than once: {o:?}",
        r.label
    );
    assert_eq!(
        s.world().copies(),
        o.sims + 1 - 8,
        "root 0 ({}): a held world was not copied: {o:?}",
        r.label
    );
}

/// A held world is a copy of the deal: every root, at one, three and eight
/// held worlds, gives the same `Outcome` as a searcher that rebuilds each one.
#[test]
fn a_held_world_plays_as_a_rebuilt_one() {
    gx_alloc::alone!();
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    for worlds in [1, 3, 8] {
        let cfg = Config {
            worlds,
            ..Config::DEFAULT
        };
        for (i, r) in fx.all().enumerate() {
            let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
            let mut held = Searcher::new(fx.program());
            let mut rebuilt = Searcher::new(fx.program());
            rebuilt.world_mut().set_hold(false);
            let one = held.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
            let two = rebuilt.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
            assert_eq!(
                one, two,
                "root {i} ({}), worlds {worlds}: the held world played differently",
                r.label
            );
        }
    }
}

/// The flat strategy rotates held worlds too: its choice and its statistics
/// are the same with the cache on and off.
#[test]
fn a_held_world_plays_the_same_in_the_flat_strategy() {
    gx_alloc::alone!();
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        worlds: 3,
        ..Config::DEFAULT
    };
    for (i, r) in fx.roots.iter().enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let mut held = gx_search::sim::flat::Searcher::new(fx.program());
        let mut rebuilt = gx_search::sim::flat::Searcher::new(fx.program());
        rebuilt.world_mut().set_hold(false);
        let one = held.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
        let two = rebuilt.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
        assert_eq!(
            one, two,
            "flat root {i} ({}): the held world played differently",
            r.label
        );
    }
}

/// A first run grows the held ring inside `search.fork` (and the tree slabs
/// inside `search.node`), a second run allocates nothing at all, and the two
/// outcomes are the same.
#[test]
fn held_worlds_allocate_only_when_a_search_starts() {
    gx_alloc::alone!();
    let _g = super::GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let fork = lookup("search.fork");
    let node = lookup("search.node");
    let cfg = Config {
        worlds: 8,
        ..Config::DEFAULT
    };
    let r = &fx.roots[0];
    let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
    let mut s = Searcher::new(fx.program());
    let (fork0, node0) = (check::counters(fork), check::counters(node));
    let armed = check::arm();
    let first = s.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
    let unscoped = armed.disarm();
    let (fork1, node1) = (check::counters(fork), check::counters(node));
    eprintln!(
        "tree: (n) root 0 ({}): first run: {unscoped} unscoped; search.fork {} allocations {} \
         bytes, search.node {} allocations {} bytes",
        r.label,
        fork1.0 - fork0.0,
        fork1.1 - fork0.1,
        node1.0 - node0.0,
        node1.1 - node0.1
    );
    assert_eq!(unscoped, 0, "the first run allocated outside a scope");
    assert!(
        fork1.0 > fork0.0,
        "the first run held no world: {fork0:?} -> {fork1:?}"
    );
    assert!(
        node1.0 > node0.0,
        "the first run reserved no tree: {node0:?} -> {node1:?}"
    );
    let armed = check::arm();
    let second = s.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
    let unscoped = armed.disarm();
    assert_eq!(unscoped, 0, "the second run allocated outside a scope");
    assert_eq!(
        check::counters(fork),
        fork1,
        "the second run grew the held ring"
    );
    assert_eq!(
        check::counters(node),
        node1,
        "the second run grew the tree slabs"
    );
    assert_eq!(first, second, "the reused ring changed the outcome");
}
