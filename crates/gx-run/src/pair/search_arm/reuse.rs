//! `pair --report reuse` (#3581): how much of a seat's last tree its next search
//! could keep. Report only; off, the cursor never moves and no game changes.
//!
//! After a search a cursor stands at the tree's root. Each decision the game
//! answers moves it: at a searched point it steps to the edge's child for the
//! same seat and kind, then onto the edge keyed as the answer. At the seat's
//! next search, before the tree is rebuilt, the visits under the node it
//! stands on are tallied as a share of the budget, apart by whether the
//! seat's library shrank (a draw: those visits come from worlds that drew
//! another card). A line that left the tree counts 0 and says why: the played
//! key was not an edge (never tried, cut, or a variant edge), or the edge had
//! no child for the point (unvisited, or a point no node was made at). The
//! tally is integers (parts per 10,000), so it ignores the thread count.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use gx_core::control::{Decision, DecisionKind};
use gx_search::sim::walk::searched;
use gx_search::tree::key::{EdgeKey, key};
use gx_search::tree::node::Tree;
use gx_state::zone;

use super::Seat;
use crate::pair::game::St;

static ON: AtomicBool = AtomicBool::new(false);

/// Turns the probe on for this process (`--report reuse`).
pub fn enable() {
    ON.store(true, Ordering::Relaxed);
}

fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Where the cursor stands in the last tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// No search yet in this game.
    Idle,
    /// On a node: its decision is posed or being answered.
    Node(u32),
    /// On the edge the game played, waiting for the next searched point.
    Edge(u32),
    /// Left the tree: the played key was not an edge, or the edge had no
    /// child for the point (the tally's `NO_EDGE` and `NO_CHILD`).
    Lost(usize),
}

const SEARCHES: usize = 0;
const KEPT: usize = 1;
const ALIVE: usize = 2;
const NO_EDGE: usize = 3;
const NO_CHILD: usize = 4;

/// Counts by [`SEARCHES`] to [`NO_CHILD`]; `KEPT` sums parts per 10,000 of the
/// budget. Row 1 is the searches after the seat drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tally([[u64; 5]; 2]);

/// What a searching seat keeps for the probe: the cursor, the tally, and the
/// seat it answers for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Probe {
    at: At,
    /// The game's previous decision, as `searched` reads it.
    prev: Option<(DecisionKind, u8, u16)>,
    /// The seat's library size when the tree was built.
    library: usize,
    tally: Tally,
    me: u8,
}

impl Probe {
    pub(super) const NEW: Probe = Probe {
        at: At::Idle,
        prev: None,
        library: 0,
        tally: Tally([[0; 5]; 2]),
        me: 0,
    };

    pub(super) fn reset(&mut self, seat: u8) {
        *self = Probe {
            tally: self.tally,
            me: seat,
            ..Probe::NEW
        };
    }

    /// A searched point of `seat` and `kind` is reached.
    fn arrive(&mut self, t: &Tree, seat: u8, kind: u8) {
        if let At::Edge(e) = self.at {
            self.at = t
                .child_for(e, seat, kind)
                .map_or(At::Lost(NO_CHILD), At::Node);
        }
    }

    /// The point the cursor stands on is answered with the edge keyed `k`.
    fn depart(&mut self, t: &Tree, k: EdgeKey) {
        if let At::Node(n) = self.at {
            let found = t.edges_of(n).find(|&e| t.edge(e).key == k);
            self.at = found.map_or(At::Lost(NO_EDGE), At::Edge);
        }
    }

    /// Tallies what `tree` still holds at the point `(seat, kind)` the seat
    /// now searches, with `library` cards left and a budget of `sims`.
    fn report(&mut self, tree: &Tree, (seat, kind): (u8, u8), library: usize, sims: u32) {
        self.arrive(tree, seat, kind);
        let (kept, how) = match self.at {
            At::Idle | At::Edge(_) => return,
            At::Node(n) => (u64::from(tree.node(n).visits), ALIVE),
            At::Lost(why) => (0, why),
        };
        let row = &mut self.tally.0[usize::from(library < self.library)];
        row[SEARCHES] += 1;
        row[KEPT] += kept * 10_000 / u64::from(sims.max(1));
        row[how] += 1;
        self.at = At::Idle;
    }
}

/// The run's tallies by arm name.
static RUN: Mutex<Vec<(String, Tally)>> = Mutex::new(Vec::new());

/// Adds a dropped arm's tally to the run's.
pub(super) fn merge(name: &str, t: &Probe) {
    if t.tally == Tally::default() {
        return;
    }
    let mut run = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let i = run.iter().position(|(n, _)| n == name).unwrap_or_else(|| {
        run.push((name.to_owned(), Tally::default()));
        run.len() - 1
    });
    let sum = run[i].1.0.iter_mut().flatten();
    sum.zip(t.tally.0.iter().flatten())
        .for_each(|(a, b)| *a += b);
}

#[cfg(test)]
pub(super) fn clear() {
    RUN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// One arm's line.
fn line(name: &str, t: &Tally) -> String {
    let all = |k: usize| t.0[0][k] + t.0[1][k];
    let pct = |row: usize| 0.01 * t.0[row][KEPT] as f64 / t.0[row][SEARCHES].max(1) as f64;
    format!(
        "pair: reuse: {name}: {} searches after an earlier one; kept {:.1}% of the budget \
         (no new hidden card: {} searches, {:.1}%; the seat drew: {} searches, {:.1}%); \
         the line stayed in the tree for {}; lost: {} played key not an edge, \
         {} edge without a child for the point",
        all(SEARCHES),
        0.01 * all(KEPT) as f64 / all(SEARCHES).max(1) as f64,
        t.0[0][SEARCHES],
        pct(0),
        t.0[1][SEARCHES],
        pct(1),
        all(ALIVE),
        all(NO_EDGE),
        all(NO_CHILD),
    )
}

/// The `--report reuse` lines, one per arm that searched, sorted by name.
pub fn report() -> String {
    let run = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let mut lines: Vec<String> = run.iter().map(|(n, t)| line(n, t)).collect();
    lines.sort();
    match lines.is_empty() {
        true => "pair: reuse: no tree search followed an earlier one".to_owned(),
        false => lines.join("\n"),
    }
}

impl Seat {
    /// Before the seat's search at `dec` rebuilds the tree: what the last one
    /// still holds there.
    pub(super) fn reuse_before(&mut self, tree: &Tree, g: &St, dec: &Decision) {
        if on() {
            let lib = library(g, self.reuse.me);
            self.reuse
                .report(tree, (dec.answerer, dec.kind as u8), lib, self.cfg.sims);
        }
    }

    /// After a search `searched` built the tree: the cursor stands at its root.
    pub(super) fn reuse_after(&mut self, g: &St, searched: bool) {
        if on() && searched {
            let p = &mut self.reuse;
            (p.at, p.library) = (At::Node(0), library(g, p.me));
        }
    }

    /// The game answered `dec` (before it is applied) with `codes[i]`.
    pub(super) fn see(&mut self, tree: &Tree, g: &St, dec: &Decision, codes: &[u32], i: u16) {
        if !on() {
            return;
        }
        let p = &mut self.reuse;
        let prev = p.prev.replace((dec.kind, dec.answerer, dec.frame));
        if !searched(dec, prev) {
            return;
        }
        p.arrive(tree, dec.answerer, dec.kind as u8);
        if let Some(&code) = codes.get(usize::from(i)) {
            p.depart(tree, key(g, dec, p.me, code, self.cfg.edge_state).0);
        }
    }
}

/// The seat's library size.
fn library(g: &St, seat: u8) -> usize {
    g.zone_slots(zone::library(usize::from(seat))).len()
}

#[cfg(test)]
mod tests {
    use gx_search::sim::MAX_CANDIDATES;
    use gx_search::tree::node::NONE;

    use super::*;

    /// A seat-0 root with edges 1 and 2; edge 1 leads to a seat-1 node with
    /// edges 7 and 8; its edge 7 to a seat-0 node. Visits 4, 3 and 3.
    fn line_of_two() -> Tree {
        let mut t = Tree::new();
        t.reserve(32);
        let r = t.add(0, 0, NONE, NONE).unwrap();
        let mut e = [0u32; MAX_CANDIDATES];
        t.visit(r, [1, 2].map(EdgeKey).into_iter(), 6, &mut e);
        let a = t.add(1, 0, r, e[0]).unwrap();
        t.visit(a, [7, 8].map(EdgeKey).into_iter(), 6, &mut e);
        let b = t.add(0, 0, a, e[0]).unwrap();
        for (n, v) in [(b, 3), (a, 3), (r, 4)] {
            (0..v).for_each(|_| t.backup(n, &[0; 4]));
        }
        t
    }

    /// A probe at the root, the game having played `keys` (seat, key) after it.
    fn walk(t: &Tree, keys: &[(u8, u64)]) -> Probe {
        let mut p = Probe::NEW;
        p.at = At::Node(0);
        p.library = 30;
        for (i, &(seat, k)) in keys.iter().enumerate() {
            if i > 0 {
                p.arrive(t, seat, 0);
            }
            p.depart(t, EdgeKey(k));
        }
        p
    }

    #[test]
    fn a_line_of_two_decisions_keeps_the_visits_under_its_node() {
        let t = line_of_two();
        let mut p = walk(&t, &[(0, 1), (1, 7)]);
        p.report(&t, (0, 0), 30, 20);
        // Node b was backed up 3 times in a budget of 20: 15%.
        assert_eq!(p.tally.0, [[1, 1_500, 1, 0, 0], [0; 5]]);
        assert_eq!(p.at, At::Idle);
    }

    #[test]
    fn a_drawn_card_is_counted_apart_and_a_lost_line_says_why() {
        let t = line_of_two();
        let mut p = walk(&t, &[(0, 1), (1, 9)]); // 9 is never an edge
        p.report(&t, (0, 0), 29, 20);
        let mut p2 = walk(&t, &[(0, 2)]); // an edge with no child
        p2.report(&t, (0, 0), 30, 20);
        let mut p3 = walk(&t, &[(0, 1)]); // its child is another seat's
        p3.report(&t, (0, 0), 30, 20);
        assert_eq!(p.tally.0, [[0; 5], [1, 0, 0, 1, 0]]);
        assert_eq!(p2.tally.0[0], [1, 0, 0, 0, 1]);
        assert_eq!(p3.tally.0[0], [1, 0, 0, 0, 1]);
        let mut idle = Probe::NEW; // no earlier search: nothing
        idle.report(&t, (0, 0), 30, 20);
        assert_eq!(idle.tally, Tally::default());
    }
}
