//! (o) the transposition table, behind `Config::tt` (experiment X1, part a).
//!
//! Five properties, over the fixture roots:
//! - the switch off is main: a reserved table changes nothing, no counter
//!   moves, and a table asked for but not reserved says so (`tt_unarmed`)
//!   without changing the search;
//! - the switch on links transpositions: the hits are not zero, root visits
//!   still sum to the scored simulations, `nodes <= sims + 2`, and two runs
//!   give equal outcomes (the table is cleared once per run, so nothing
//!   carries over);
//! - `backup_path` is `backup`: with no transposition linked the two write the
//!   same bytes, so the switch off is main node for node;
//! - a node's key is the seat-masked position: the eight redealt worlds of one
//!   root give one key for the searching seat, and a public change (one point
//!   of life) gives another;
//! - a position the path already holds ends the simulation there, and that
//!   simulation is still scored and backed up.
//!
//! Nothing here is on by default; the switch is X1b's and X1c's to measure.

use gx_search::determinise::{Dv, Redeal, St, world_seed};
use gx_search::sim::leaf::POT;
use gx_search::sim::{Config, MAX_CANDIDATES};
use gx_search::tree::key::EdgeKey;
use gx_search::tree::node::{NONE, Tree};
use gx_search::tree::tt::Tt;
use gx_search::tree::{Outcome, Searcher};
use gx_prog::spell::tally::{CASTS, Clamp};
use gx_state::event::EmitStore;
use gx_state::play::fork;

use super::roots;
use super::{GATE, SEED, outcome};

/// The outcome with the unarmed flag masked out: that flag is the only field a
/// run without a table may change.
fn unarmed(o: &Outcome) -> Outcome {
    Outcome {
        tt_unarmed: false,
        ..*o
    }
}

/// (o) The path backup is the parent backup: with no transposition linked,
/// `backup_path` writes the same bytes as `backup` (and `backup_edge`), so the
/// switch off is main node for node, not only outcome for outcome.
#[test]
fn backup_path_is_backup() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let v = [POT / 2, POT / 4, POT / 8, POT / 3];
    let mut want = Tree::new();
    want.reserve(4);
    let r = want.add(0, 0, NONE, NONE).unwrap();
    let mut av = [0u32; MAX_CANDIDATES];
    let (n, _) = want.visit(
        r,
        [EdgeKey(1), EdgeKey(2)].into_iter(),
        MAX_CANDIDATES,
        &mut av,
    );
    let e = want.select(r, &av[..n]).unwrap();
    let c = want.add(1, 0, r, e).unwrap();
    want.backup(c, &v);
    let mut got = Tree::new();
    got.reserve(4);
    let r2 = got.add(0, 0, NONE, NONE).unwrap();
    let (n, _) = got.visit(
        r2,
        [EdgeKey(1), EdgeKey(2)].into_iter(),
        MAX_CANDIDATES,
        &mut av,
    );
    let e2 = got.select(r2, &av[..n]).unwrap();
    let c2 = got.add(1, 0, r2, e2).unwrap();
    got.backup_path(&[(r2, e2)], Some(c2), &v);
    same_tree(&want, &got, "a leaf");
    // The edge that took the simulation but has no child (`backup_edge`).
    want.backup_edge(r, e, &v);
    got.backup_path(&[(r2, e2)], None, &v);
    same_tree(&want, &got, "no child");
}

/// Every node's visits and sum, and every edge's count, in `got` as in `want`.
fn same_tree(want: &Tree, got: &Tree, what: &str) {
    assert_eq!(want.len(), got.len(), "{what}: node count");
    for i in 0..want.len() {
        assert_eq!(want.node(i).visits, got.node(i).visits, "{what}: node {i}");
        assert_eq!(want.sum(i), got.sum(i), "{what}: node {i}'s sum");
    }
    let edges = want.len() * MAX_CANDIDATES as u32;
    for x in 0..edges {
        assert_eq!(want.edge(x).n, got.edge(x).n, "{what}: edge {x}");
    }
}

/// (o) A reserved table with the switch off is main, exactly.
#[test]
fn tt_off_is_main() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 64,
        ..Config::DEFAULT
    };
    assert!(!cfg.tt, "the switch is off by default");
    let mut plain = Searcher::new(fx.program());
    let mut reserved = Searcher::new(fx.program());
    reserved.tt_reserve(4096);
    for (i, r) in fx.all().enumerate() {
        let off = outcome(&mut plain, r, fx.program(), SEED, &cfg);
        let with = outcome(&mut reserved, r, fx.program(), SEED, &cfg);
        assert_eq!(
            off, with,
            "root {i} ({}): a reserved table moved the search",
            r.label
        );
        assert_eq!(
            (with.tt_probes, with.tt_hits, with.tt_cycles, with.tt_full),
            (0, 0, 0, 0),
            "root {i}: a counter with the switch off"
        );
        assert!(!with.tt_unarmed, "root {i}: a reserved table is armed");
        // The switch on with no table reserved is off, and says so.
        let asked = Config { tt: true, ..cfg };
        let fallback = outcome(&mut plain, r, fx.program(), SEED, &asked);
        assert!(fallback.tt_unarmed, "root {i}: an unreserved table");
        assert_eq!(
            unarmed(&fallback),
            unarmed(&off),
            "root {i} ({}): the switch on without a table moved the search",
            r.label
        );
    }
}

/// (o) With the switch on, transpositions are linked and the backup still adds
/// up.
#[test]
fn tt_on_links_transpositions_shard_d() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 400,
        tt: true,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    s.tt_reserve(4096);
    let mut hits = 0u32;
    for (i, r) in fx.all().enumerate() {
        let one = outcome(&mut s, r, fx.program(), SEED, &cfg);
        let two = outcome(&mut s, r, fx.program(), SEED, &cfg);
        eprintln!(
            "tree: (o) root {i} ({}): probes {} hits {} cycles {} full {} nodes {} scored {}",
            r.label, one.tt_probes, one.tt_hits, one.tt_cycles, one.tt_full, one.nodes, one.scored
        );
        assert!(one.searched && one.scored > 0, "root {i}: {one:?}");
        assert!(!one.tt_unarmed, "root {i}: the table was reserved");
        let visits: u32 = one.root_visits[..usize::from(one.root_n)].iter().sum();
        assert_eq!(visits, one.scored, "root {i} ({}): {one:?}", r.label);
        assert_eq!(
            s.tree().node(0).visits,
            one.scored,
            "root {i}: the root node"
        );
        assert!(one.nodes <= cfg.sims + 2, "root {i}: {} nodes", one.nodes);
        assert_eq!(one, two, "root {i} ({}): the same searcher, twice", r.label);
        hits += one.tt_hits;
    }
    assert!(hits > 0, "no transposition was linked in any root");
}

/// (o) The key is the seat-masked position, not the world's deal.
#[test]
fn key_ignores_the_redeal() {
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tt = Tt::new(64);
    let mut redeal = Redeal::new();
    let mut worlds = 0u32;
    for (i, r) in fx.all().enumerate() {
        let seat = r.dec.answerer;
        let mut keys: Vec<u64> = Vec::new();
        for w in 0..8 {
            let mut g = Box::new(St::EMPTY);
            let mut d = Box::new(Dv::ZERO);
            if redeal
                .world(&r.g, &r.d, &mut g, &mut d, seat, world_seed(SEED, w))
                .is_err()
            {
                continue;
            }
            keys.push(tt.key(&g, &Clamp::MASKED, seat));
            worlds += 1;
        }
        assert!(
            keys.len() >= 2,
            "root {i} ({}): {} worlds",
            r.label,
            keys.len()
        );
        assert!(
            keys.iter().all(|&k| k == keys[0]),
            "root {i} ({}): the redeal moved the key: {keys:?}",
            r.label
        );
        // A public change moves it: one point of life for the searching seat.
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        if redeal
            .world(&r.g, &r.d, &mut g, &mut d, seat, world_seed(SEED, 0))
            .is_err()
        {
            continue;
        }
        let at = keys[0];
        g.regions().seats[usize::from(seat)].life += 1;
        let moved = tt.key(&g, &Clamp::MASKED, seat);
        assert_ne!(
            moved, at,
            "root {i} ({}): a point of life did not move the key",
            r.label
        );
    }
    assert!(worlds >= 16, "only {worlds} worlds were built");
}

/// (o) A position the path already holds ends the simulation there
/// (`tt_cycles`), and that simulation is still scored and backed up.
#[test]
fn a_repeated_position_on_the_path_ends_the_simulation_shard_e() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 400,
        worlds: 4,
        candidates: 2,
        tt: true,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    s.tt_reserve(4096);
    let mut cycles = 0u32;
    for (i, r) in fx.all().enumerate() {
        let one = outcome(&mut s, r, fx.program(), SEED, &cfg);
        if !one.searched {
            continue;
        }
        let two = outcome(&mut s, r, fx.program(), SEED, &cfg);
        eprintln!(
            "tree: (o) cycle root {i} ({}): probes {} hits {} cycles {} scored {}",
            r.label, one.tt_probes, one.tt_hits, one.tt_cycles, one.scored
        );
        let visits: u32 = one.root_visits[..usize::from(one.root_n)].iter().sum();
        assert_eq!(visits, one.scored, "root {i} ({}): {one:?}", r.label);
        assert_eq!(s.tree().node(0).visits, one.scored, "root {i}",);
        assert_eq!(one, two, "root {i} ({}): the same searcher, twice", r.label);
        cycles += one.tt_cycles;
    }
    assert!(cycles > 0, "no simulation met its own path");
}

/// (o) Two positions that differ only in a this-turn tally across a
/// threshold the program compares share a key when its cap is 0 and have two
/// when the cap is the constant plus one (CR 104.4b, 500.4, 611.3a).
#[test]
fn key_tells_a_tally_threshold_apart_under_the_programs_cap() {
    let Some(fx) = roots::build() else {
        return;
    };
    let r = fx.all().next().expect("a root");
    let seat = r.dec.answerer;
    let mut tt = Tt::new(64);
    let mut g = Box::new(St::EMPTY);
    fork::copy_store(&r.g, &mut g);
    let id = usize::from(CASTS);
    let s = usize::from(seat);
    g.regions().history[s][id] = 1;
    let mut cap = Clamp::MASKED;
    cap.compares(CASTS, 2);
    assert_eq!(cap.of(id), 3);
    let (m1, c1) = (tt.key(&g, &Clamp::MASKED, seat), tt.key(&g, &cap, seat));
    g.regions().history[s][id] = 2;
    let (m2, c2) = (tt.key(&g, &Clamp::MASKED, seat), tt.key(&g, &cap, seat));
    assert_eq!(m1, m2, "cap 0: one key");
    assert_ne!(c1, c2, "cap 3: two keys");
}
