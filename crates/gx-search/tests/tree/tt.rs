//! (o) the transposition table, behind `Config::tt` (experiment X1, part a).
//!
//! Three properties, over the fixture roots:
//! - the switch off is main: a reserved table changes nothing, no counter
//!   moves, and a table asked for but not reserved says so (`tt_unarmed`)
//!   without changing the search;
//! - the switch on links transpositions: the hits are not zero, root visits
//!   still sum to the scored simulations, `nodes <= sims + 2`, and two runs
//!   give equal outcomes (the table is cleared once per run, so nothing
//!   carries over);
//! - `backup_path` is `backup`: with no transposition linked the two write the
//!   same bytes, so the switch off is main node for node.
//!
//! Nothing here is on by default; the switch is X1b's and X1c's to measure. The
//! key against the redeal and the loop that ends a simulation on its own path
//! are SRCH-X1a-2's (`agy-srch-x1a-2`).

use gx_search::sim::leaf::POT;
use gx_search::sim::{Config, MAX_CANDIDATES};
use gx_search::tree::key::EdgeKey;
use gx_search::tree::node::{NONE, Tree};
use gx_search::tree::{Outcome, Searcher};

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
fn tt_on_links_transpositions() {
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
