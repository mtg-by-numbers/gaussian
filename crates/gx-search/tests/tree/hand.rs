//! (e) and (f): hand-built trees, no card data.
//!
//! (e) A root with two children whose acting seats and leaf vectors are all
//! rotated by `k` seats gives the same selections and sums rotated by `k`:
//! the tree reads seats through the node, never a fixed index (audit F12).
//!
//! (f) No scalar reaches max-n (lesson B1): an opponent node whose best edge
//! for itself is the searching seat's worst ends up visiting that edge most.

use gx_search::sim::leaf::POT;
use gx_search::sim::{Config, MAX_CANDIDATES, SEATS};
use gx_search::tree::key::EdgeKey;
use gx_search::tree::node::{NONE, Tree};

const A: EdgeKey = EdgeKey(1);
const B: EdgeKey = EdgeKey(2);

/// `v` with seat `s`'s entry moved to seat `(s + k) % SEATS`.
fn rotate(v: [i64; SEATS], k: usize) -> [i64; SEATS] {
    let mut r = [0; SEATS];
    for (s, &x) in v.iter().enumerate() {
        r[(s + k) % SEATS] = x;
    }
    r
}

/// The leaf of edge `which` at iteration `i`, before rotation: edge A is
/// better for seat 0 early, edge B catches up, so selection switches.
fn leaf(which: usize, i: usize) -> [i64; SEATS] {
    let t = i as i64;
    match which {
        0 => [POT / 2 - 900 * t, POT / 4, POT / 8, POT / 8 + 900 * t],
        _ => [POT / 3 + 300 * t, POT / 3, POT / 6, POT / 6 - 300 * t],
    }
}

/// Runs the script rotated by `k`: the selections (as edge positions) and
/// the tree.
fn script(k: usize) -> (Vec<u32>, Tree) {
    let mut t = Tree::new();
    t.reserve(16);
    let root = t.add(k as u8 % SEATS as u8, 0, NONE, NONE).unwrap();
    let mut picks = Vec::new();
    for i in 0..12 {
        let mut av = [0u32; MAX_CANDIDATES];
        let (n, _) = t.visit(root, [A, B].into_iter(), MAX_CANDIDATES, &mut av);
        let e = t.select(root, &av[..n]).unwrap();
        let pos = e - t.node(root).first_edge;
        picks.push(pos);
        let mut child = t.edge(e).child;
        if child == NONE {
            let seat = ((1 + pos as usize + k) % SEATS) as u8;
            child = t.add(seat, 0, root, e).unwrap();
        }
        t.backup(child, &rotate(leaf(pos as usize, i), k));
    }
    (picks, t)
}

#[test]
fn rotating_the_seats_rotates_the_sums_and_keeps_the_selections() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let (p0, t0) = script(0);
    assert!(
        p0.contains(&0) && p0.contains(&1),
        "the script must visit both edges: {p0:?}"
    );
    for k in 1..SEATS {
        let (pk, tk) = script(k);
        assert_eq!(p0, pk, "rotation {k}: the selections moved");
        assert_eq!(t0.len(), tk.len(), "rotation {k}: node count");
        for i in 0..t0.len() {
            assert_eq!(
                rotate(t0.sum(i), k),
                tk.sum(i),
                "rotation {k}: node {i}'s sum"
            );
            assert_eq!(
                t0.node(i).visits,
                tk.node(i).visits,
                "rotation {k}: node {i}"
            );
        }
    }
}

/// An opponent (seat 1) node: edge A is the searching seat's best and seat
/// 1's worst; edge B the reverse.
fn opponent_run(seat: u8) -> (u32, u32) {
    explore_run(seat, Config::DEFAULT.cpuct)
}

/// [`opponent_run`] at exploration constant `cpuct` (Q16).
fn explore_run(seat: u8, cpuct: u32) -> (u32, u32) {
    let mut t = Tree::new();
    t.set_cpuct(cpuct);
    t.reserve(256);
    let node = t.add(seat, 0, NONE, NONE).unwrap();
    let va = [POT * 9 / 10, POT / 10, 0, 0];
    let vb = [POT / 10, POT * 9 / 10, 0, 0];
    for _ in 0..200 {
        let mut av = [0u32; MAX_CANDIDATES];
        let (n, _) = t.visit(node, [A, B].into_iter(), MAX_CANDIDATES, &mut av);
        let e = t.select(node, &av[..n]).unwrap();
        let mut child = t.edge(e).child;
        if child == NONE {
            child = t.add(0, 0, node, e).unwrap();
        }
        let v = if t.edge(e).key == A { va } else { vb };
        t.backup(child, &v);
    }
    let first = t.node(node).first_edge;
    let n_of = |k: EdgeKey| {
        (first..first + 2)
            .find(|&e| t.edge(e).key == k)
            .map_or(0, |e| t.edge(e).n)
    };
    (n_of(A), n_of(B))
}

#[test]
fn an_opponent_node_picks_its_own_best() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let (a, b) = opponent_run(1);
    eprintln!("tree: (f) opponent seat 1: edge A (seat 0's best) {a} visits, edge B (its own) {b}");
    assert!(
        b > 4 * a,
        "the opponent node followed the searching seat's value: A {a}, B {b}"
    );
    // The control: the same node acting for seat 0 picks A.
    let (a0, b0) = opponent_run(0);
    assert!(a0 > 4 * b0, "seat 0's node: A {a0}, B {b0}");
}

/// `Config::cpuct` reaches selection: at 64 times the default the worse edge
/// takes far more of the visits than at the default.
#[test]
fn a_larger_exploration_constant_visits_the_worse_edge_more() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let (a, _) = explore_run(1, Config::DEFAULT.cpuct);
    let (wide, _) = explore_run(1, Config::DEFAULT.cpuct * 64);
    assert!(wide > 2 * a, "cpuct x64: edge A {wide} visits, default {a}");
}

/// The availability rule: an edge's `avail` counts only the visits in which
/// its key was offered, and selection never picks an edge not offered.
#[test]
fn availability_counts_only_the_visits_an_edge_was_legal() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let mut t = Tree::new();
    t.reserve(64);
    let node = t.add(0, 0, NONE, NONE).unwrap();
    for i in 0..30 {
        let offered: &[EdgeKey] = if i % 3 == 0 { &[A, B] } else { &[A] };
        let mut av = [0u32; MAX_CANDIDATES];
        let (n, _) = t.visit(node, offered.iter().copied(), MAX_CANDIDATES, &mut av);
        assert_eq!(n, offered.len());
        let e = t.select(node, &av[..n]).unwrap();
        assert!(
            offered.contains(&t.edge(e).key),
            "visit {i}: an unoffered edge"
        );
        let mut child = t.edge(e).child;
        if child == NONE {
            child = t.add(1, 0, node, e).unwrap();
        }
        t.backup(child, &[POT / 4; SEATS]);
    }
    let first = t.node(node).first_edge;
    let (ea, eb) = (t.edge(first), t.edge(first + 1));
    assert_eq!((ea.key, ea.avail), (A, 30));
    assert_eq!((eb.key, eb.avail), (B, 10));
    assert_eq!(ea.n + eb.n, 30);
}

/// Root visits concentrate on a clearly better action. One edge's leaf is
/// worth 1,000 more to the acting seat (about 1.5% of the pot, the size of
/// the gaps the heuristic leaf gives between real actions); after 100 visits
/// it holds most of them. Before the values were rescaled to their span, the
/// exploration term dwarfed such gaps and the visits stayed near uniform.
#[test]
fn root_visits_concentrate_on_a_clearly_better_action() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let keys = [EdgeKey(1), EdgeKey(2), EdgeKey(3)];
    let mut t = Tree::new();
    t.reserve(128);
    let root = t.add(0, 0, NONE, NONE).unwrap();
    for i in 0..100 {
        let mut av = [0u32; MAX_CANDIDATES];
        let (n, _) = t.visit(root, keys.iter().copied(), MAX_CANDIDATES, &mut av);
        let e = t.select(root, &av[..n]).unwrap();
        let mut child = t.edge(e).child;
        if child == NONE {
            child = t.add(1, 0, root, e).unwrap();
        }
        // A small, deterministic wobble so no two leaves are equal.
        let wobble = (i as i64 * 37) % 200 - 100;
        let better = if t.edge(e).key == keys[1] { 1_000 } else { 0 };
        let me = POT / 4 + better + wobble;
        let rest = (POT - me) / 3;
        t.backup(child, &[me, rest, rest, POT - me - 2 * rest]);
    }
    let first = t.node(root).first_edge;
    let n: Vec<u32> = (first..first + 3).map(|e| t.edge(e).n).collect();
    eprintln!("tree: concentration on the better action: visits {n:?}");
    assert!(
        n[1] >= 70,
        "the better action has only {} of 100 visits: {n:?}",
        n[1]
    );
}
