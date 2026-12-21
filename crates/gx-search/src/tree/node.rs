//! `gx-search::tree::node`: the node, edge and value-vector slabs, the
//! availability count, PUCT selection and the max-n backup.
//!
//! Three slabs, `u32` indices only, no pointers and no hash map. Their
//! capacity is SG1's signed formula (`alloc/signoffs.toml`, `search.node`):
//! for a budget of `S` simulations, `S + 2` nodes, `6` edges a node and one
//! value vector (one `i64` per seat) a node. A node's edges are the six slots
//! from `node x 6`, so a node needs no edge allocator. [`Tree::reserve`] is
//! the only allocating call, inside `alloc_scope!(search.node)`, and it grows
//! only: a later search at the same budget reuses the slabs.
//!
//! **Selection** at a node is PUCT over the edges available this visit, in
//! integers (`i128`), for the node's acting seat `s` alone:
//!
//! ```text
//! q     = sum(children.sum[s]) / sum(children.visits)  (Q16 of the pot)
//!         or, unvisited, the node's own mean for s (first-play value),
//!         less `Config::fpu` (0 by default), at least 0
//! Q     = (q - lo) x 65_536 / (hi - lo)         (lo, hi: the least and
//!         greatest q among the available edges; 0 when they are equal)
//! P     = 65_536 / A                            (A = available candidates)
//!         or, with a net prior, p(e) x 65_536 / sum(p over the available)
//! score = Q + C x P x isqrt(avail << 16) / ((1 + n) x 65_536 x 256)
//! C     = 81_920                                (1.25 in Q16)
//! ```
//!
//! The rescale (S3): the heuristic leaf's differences between actions are
//! about 1% of the pot, far below the exploration term at `C = 1.25`, so
//! without it the visits stayed near uniform. Rescaling each node's values to
//! their own span makes `C` mean the same at every node whatever the leaf's
//! scale (as MuZero's min-max normalisation does, per node rather than per
//! tree). `avail` is the edge's availability count: the visits in which it was
//! legal, not its parent's visits (the availability rule). Ties go to the
//! candidate order.
//!
//! **A net prior** (N2, `[seat.eval] prior = "net"`, [`Tree::set_priors`]):
//! a node's priors are computed once, where the world that creates the node
//! stands, over that world's candidates ([`Priors`], `crate::eval`), and
//! kept as pending entries in the node's edge slots past `n_edges`
//! ([`Tree::seed`]); an edge takes its pending prior when [`Tree::visit`]
//! adds it. An edge first listed by a later world has no prior (0) and reads
//! the uniform share `65_536 / A` of that visit. `P` is each available
//! edge's prior over their sum, so the priors of the edges a visit offers
//! always sum to one. With priors off (the default) `P` is `65_536 / A`, bit
//! for bit the uniform prior, and the pending entries are never written.
//!
//! An edge has one child until a simulation reaches a different point than
//! the edge's child: then it appends a *sibling* child (`Node::next`), and `q`
//! is the visit-weighted mean over the chain, so that simulation's value
//! reaches the edge. One child gives the single child's mean bit for bit.
//!
//! **Backup** is max-n (D2 (c)): the leaf's whole value vector is added to
//! every node on the path, so each node's selection reads its own seat's
//! entry. No scalar is ever formed (lesson B1). The path is the simulation's,
//! passed in ([`Tree::backup_path`]), not each node's `parent`/`via`: a
//! transposition ([`Tree::link`]) makes a node shared, and a shared node has
//! no one parent.

use crate::sim::{MAX_CANDIDATES, SEATS};

use super::key::EdgeKey;

/// No node: an edge with no child, the root's parent.
pub const NONE: u32 = u32::MAX;
/// The exploration constant, 1.25 in Q16.
pub const C_PUCT: i128 = 81_920;
/// One in Q16.
pub const ONE: i128 = 65_536;
/// Node `kind` of a terminal node: the game was over there.
pub const KIND_OVER: u8 = 0xF0;
/// Node `kind` of a leaf at the decision cap.
pub const KIND_CAPPED: u8 = 0xF1;
/// Node `seat` of a terminal or capped node.
pub const NO_SEAT: u8 = 0xFF;

/// One tree node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    /// The acting seat (absolute), or [`NO_SEAT`].
    pub seat: u8,
    /// The decision kind (`DecisionKind as u8`), [`KIND_OVER`] or [`KIND_CAPPED`].
    pub kind: u8,
    /// Edges in use.
    pub n_edges: u8,
    /// The node's depth: the root is 0.
    pub depth: u8,
    /// Its first edge's index (`node x 6`).
    pub first_edge: u32,
    /// The parent node, or [`NONE`].
    pub parent: u32,
    /// The parent's edge that leads here, or [`NONE`].
    pub via: u32,
    /// Simulations backed up through this node.
    pub visits: u32,
    /// The next child under the same parent edge (a sibling reached by a
    /// different `(seat, kind)`), or [`NONE`].
    pub next: u32,
}

impl Node {
    /// An unused node.
    pub const EMPTY: Node = Node {
        seat: NO_SEAT,
        kind: 0,
        n_edges: 0,
        depth: 0,
        first_edge: 0,
        parent: NONE,
        via: NONE,
        visits: 0,
        next: NONE,
    };

    /// Whether the node is a terminal or capped leaf.
    pub fn leaf(&self) -> bool {
        self.kind == KIND_OVER || self.kind == KIND_CAPPED
    }
}

/// One tree edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    /// The action's key.
    pub key: EdgeKey,
    /// The child node, or [`NONE`].
    pub child: u32,
    /// Simulations through this edge.
    pub n: u32,
    /// Visits of the parent in which this edge was available.
    pub avail: u32,
    /// Its prior in shares of 65,536 ([`Tree::seed`]); 0 when it has none
    /// (priors off, or an edge first listed by a later world).
    pub prior: u32,
}

// The prior sits in the padding the key's alignment leaves: an edge is the
// same 24 bytes, so the signed slab formula is unchanged.
const _: () = assert!(core::mem::size_of::<Edge>() == 24);

/// A node's net prior over one world's candidates: `n` keys in candidate
/// order and each one's share of 65,536 (at least 1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Priors {
    /// Entries set.
    pub n: u8,
    /// The candidates' keys.
    pub key: [EdgeKey; MAX_CANDIDATES],
    /// Their priors.
    pub p: [u32; MAX_CANDIDATES],
}

impl Edge {
    /// An unused edge.
    pub const EMPTY: Edge = Edge {
        key: EdgeKey(0),
        child: NONE,
        n: 0,
        avail: 0,
        prior: 0,
    };
}

/// The bytes the signed formula allows for a budget of `sims` simulations.
pub const fn formula_bytes(sims: u32) -> usize {
    let nodes = sims as usize + 2;
    nodes * core::mem::size_of::<Node>()
        + nodes * MAX_CANDIDATES * core::mem::size_of::<Edge>()
        + nodes * SEATS * core::mem::size_of::<i64>()
}

/// The slabs.
pub struct Tree {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    sums: Vec<[i64; SEATS]>,
    len: u32,
    /// The exploration constant in Q16 ([`C_PUCT`] until a search sets it).
    cpuct: i128,
    /// The first-play reduction in Q16 of the pot ([`Tree::set_fpu`]).
    fpu: i128,
    /// Whether selection reads the edges' priors ([`Tree::set_priors`]).
    priors: bool,
    /// When `Some(me)`, opponent nodes select by `ONE - q(me)` (paranoid
    /// TP-MCTS) instead of their own seat's `q(seat)` (max-n).
    paranoid: Option<u8>,
}

impl Default for Tree {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            sums: Vec::new(),
            len: 0,
            cpuct: C_PUCT,
            fpu: 0,
            priors: false,
            paranoid: None,
        }
    }
}

impl Tree {
    /// An empty tree with no slabs.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the exploration constant, in Q16 (`Config::cpuct`).
    pub fn set_cpuct(&mut self, cpuct: u32) {
        self.cpuct = i128::from(cpuct);
    }

    /// Sets the first-play reduction, in Q16 of the pot (`Config::fpu`).
    pub fn set_fpu(&mut self, fpu: u32) {
        self.fpu = i128::from(fpu);
    }

    /// Whether selection reads the edges' priors (a net prior); off, `P` is
    /// the uniform `65_536 / A`.
    pub fn set_priors(&mut self, on: bool) {
        self.priors = on;
    }

    /// Whether selection reads the edges' priors ([`Tree::set_priors`]).
    pub fn has_priors(&self) -> bool {
        self.priors
    }

    /// Sets paranoid opponent selection for `me` (`None` = default max-n).
    pub fn set_paranoid(&mut self, me: Option<u8>) {
        self.paranoid = me;
    }

    /// Key `k`'s seeded prior at node `i` (from its active edges or pending
    /// prior slots), or `0` when priors are off or `k` has no seeded prior.
    pub fn prior_for(&self, i: u32, k: EdgeKey) -> u32 {
        if !self.priors {
            return 0;
        }
        for e in self.edges_of_slots(i) {
            let edge = &self.edges[e as usize];
            if edge.key == k && edge.prior != 0 {
                return edge.prior;
            }
        }
        0
    }

    /// Writes `p` as node `i`'s pending priors: the slots past its edges in
    /// use hold `(key, prior)` until [`Tree::visit`] adds an edge of that
    /// key. Call it on a node with no edge yet; a key past the slots is
    /// dropped.
    pub fn seed(&mut self, i: u32, p: &Priors) {
        let n = &self.nodes[i as usize];
        let (first, used) = (n.first_edge, u32::from(n.n_edges));
        let free = (used..MAX_CANDIDATES as u32).map(|s| first + s);
        for (e, (&key, &prior)) in free.zip(p.key.iter().zip(&p.p).take(usize::from(p.n))) {
            self.edges[e as usize] = Edge {
                key,
                prior,
                ..Edge::EMPTY
            };
        }
    }

    /// Node capacity.
    pub fn capacity(&self) -> usize {
        self.nodes.len()
    }

    /// Makes room for a search of `sims` simulations and empties the tree.
    /// Allocates (inside `alloc_scope!(search.node)`) only when the slabs
    /// held are smaller than the formula; otherwise resets in place.
    pub fn reserve(&mut self, sims: u32) {
        let need = sims as usize + 2;
        if self.nodes.len() < need {
            gx_alloc::alloc_scope!(search.node);
            self.nodes = vec![Node::EMPTY; need];
            self.edges = vec![Edge::EMPTY; need * MAX_CANDIDATES];
            self.sums = vec![[0; SEATS]; need];
        }
        self.len = 0;
    }

    /// Empties the tree without freeing its slabs.
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Nodes in use.
    pub fn len(&self) -> u32 {
        self.len
    }

    /// Whether the tree has no node.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Node `i`.
    pub fn node(&self, i: u32) -> &Node {
        &self.nodes[i as usize]
    }

    /// Edge `e`.
    pub fn edge(&self, e: u32) -> &Edge {
        &self.edges[e as usize]
    }

    /// Node `i`'s value sum.
    pub fn sum(&self, i: u32) -> [i64; SEATS] {
        self.sums[i as usize]
    }

    /// Node `i`'s edges in use.
    pub fn edges_of(&self, i: u32) -> core::ops::Range<u32> {
        let n = &self.nodes[i as usize];
        n.first_edge..n.first_edge + u32::from(n.n_edges)
    }

    /// Edge `e`'s children, the first one first, then its siblings in the
    /// order they were added.
    pub fn children(&self, e: u32) -> impl Iterator<Item = u32> + '_ {
        let mut next = self.edges[e as usize].child;
        core::iter::from_fn(move || {
            let c = next;
            if c == NONE {
                return None;
            }
            next = self.nodes[c as usize].next;
            Some(c)
        })
    }

    /// Edge `e`'s child acting for `(seat, kind)`, if it has one.
    pub fn child_for(&self, e: u32, seat: u8, kind: u8) -> Option<u32> {
        self.children(e).find(|&c| {
            let n = &self.nodes[c as usize];
            (n.seat, n.kind) == (seat, kind)
        })
    }

    /// Adds a node acting for `seat` at `kind`, under `via` of `parent` (or
    /// [`NONE`] for the root); `None` when the slab is full. Under an edge
    /// that already has a child, the node is appended as a sibling instead of
    /// becoming the edge's child.
    pub fn add(&mut self, seat: u8, kind: u8, parent: u32, via: u32) -> Option<u32> {
        let i = self.len;
        if i as usize >= self.nodes.len() {
            return None;
        }
        let depth = if parent == NONE {
            0
        } else {
            self.nodes[parent as usize].depth.saturating_add(1)
        };
        self.nodes[i as usize] = Node {
            seat,
            kind,
            n_edges: 0,
            depth,
            first_edge: i * MAX_CANDIDATES as u32,
            parent,
            via,
            visits: 0,
            next: NONE,
        };
        self.sums[i as usize] = [0; SEATS];
        for e in self.edges_of_slots(i) {
            self.edges[e as usize] = Edge::EMPTY;
        }
        if via != NONE {
            let first = self.edges[via as usize].child;
            if first == NONE {
                self.edges[via as usize].child = i;
            } else {
                let mut c = first;
                loop {
                    let next = self.nodes[c as usize].next;
                    if next == NONE {
                        break;
                    }
                    c = next;
                }
                self.nodes[c as usize].next = i;
            }
        }
        self.len += 1;
        Some(i)
    }

    fn edges_of_slots(&self, i: u32) -> core::ops::Range<u32> {
        let f = i * MAX_CANDIDATES as u32;
        f..f + MAX_CANDIDATES as u32
    }

    /// Points edge `e` at node `h`: a transposition, so `h` is shared by more
    /// than one edge and [`Node::parent`]/[`Node::via`] no longer name one
    /// path through it ([`Tree::backup_path`]). `e` must have no child yet (a
    /// linked edge is one the transposition table found empty).
    pub fn link(&mut self, e: u32, h: u32) {
        self.edges[e as usize].child = h;
    }

    /// One visit of node `i` with the available keys `keys` in candidate
    /// order: each key's edge (appended while the node has fewer than `cap`
    /// edges) gets `avail += 1` and is written to `out` in the same order.
    /// Returns how many edges are available, and how many keys found no room
    /// (the cut).
    pub fn visit(
        &mut self,
        i: u32,
        keys: impl Iterator<Item = EdgeKey>,
        cap: usize,
        out: &mut [u32; MAX_CANDIDATES],
    ) -> (usize, u32) {
        let cap = cap.clamp(1, MAX_CANDIDATES);
        let (mut n, mut cut) = (0usize, 0u32);
        for k in keys {
            let found = self.edges_of(i).find(|&e| self.edges[e as usize].key == k);
            let e = match found {
                Some(e) => e,
                None => {
                    let node = &mut self.nodes[i as usize];
                    if usize::from(node.n_edges) >= cap {
                        cut += 1;
                        continue;
                    }
                    let e = node.first_edge + u32::from(node.n_edges);
                    node.n_edges += 1;
                    let prior = if self.priors {
                        self.pending(i, e, k)
                    } else {
                        0
                    };
                    self.edges[e as usize] = Edge {
                        key: k,
                        prior,
                        ..Edge::EMPTY
                    };
                    e
                }
            };
            self.edges[e as usize].avail += 1;
            if let Some(o) = out.get_mut(n) {
                *o = e;
                n += 1;
            }
        }
        (n, cut)
    }

    /// The pending prior of key `k` among node `i`'s slots from `e` (its next
    /// edge) on, 0 when none. The entry is swapped into `e`'s slot, so the
    /// entry `e` held stays pending; with none, an empty slot is swapped in,
    /// so a key no pending entry names takes no pending entry's place while
    /// a slot is free.
    fn pending(&mut self, i: u32, e: u32, k: EdgeKey) -> u32 {
        let end = self.nodes[i as usize].first_edge + MAX_CANDIDATES as u32;
        let held = |t: &Self, j: u32| {
            let p = &t.edges[j as usize];
            p.key == k && p.prior != 0
        };
        let at = (e..end).find(|&j| held(self, j));
        let j = at.or_else(|| (e..end).find(|&j| self.edges[j as usize].prior == 0));
        if let Some(j) = j {
            self.edges.swap(e as usize, j as usize);
        }
        at.map_or(0, |_| self.edges[e as usize].prior)
    }

    /// The node's mean for `seat` in Q16, 0 before any visit.
    fn mean(&self, i: u32, seat: usize) -> i128 {
        let n = &self.nodes[i as usize];
        if n.visits == 0 {
            return 0;
        }
        i128::from(self.sums[i as usize][seat]) / i128::from(n.visits)
    }

    /// Edge `e`'s value for node `i`'s acting seat in Q16 of the pot: the
    /// visit-weighted mean over its children (one child gives that child's
    /// mean, as before), or, with no child visit yet, the node's own mean
    /// (first-play value). Under paranoid mode (`self.paranoid == Some(me)`),
    /// opponent nodes score `ONE - q(me)`.
    pub fn q(&self, i: u32, e: u32) -> i128 {
        let actor = usize::from(self.nodes[i as usize].seat) % SEATS;
        let (seat, invert) = match self.paranoid {
            Some(me) if usize::from(me) != actor => (usize::from(me) % SEATS, true),
            _ => (actor, false),
        };
        let raw = if self.edges[e as usize].child == NONE {
            self.mean(i, seat)
        } else {
            let (mut sum, mut visits) = (0i128, 0i128);
            for c in self.children(e) {
                sum += i128::from(self.sums[c as usize][seat]);
                visits += i128::from(self.nodes[c as usize].visits);
            }
            if visits > 0 {
                sum / visits
            } else {
                self.mean(i, seat)
            }
        };
        if invert { ONE - raw } else { raw }
    }

    /// The value selection reads for edge `e`: [`Tree::q`], less the
    /// first-play reduction (at least 0) while no simulation has scored a
    /// child of `e`. The reduction comes off the value the node maximises, so
    /// after a paranoid node's inversion. [`Tree::q_of`] never reads it.
    fn play_q(&self, i: u32, e: u32) -> i128 {
        let q = self.q(i, e);
        if self.fpu == 0 || self.children(e).any(|c| self.nodes[c as usize].visits > 0) {
            return q;
        }
        (q - self.fpu).max(0)
    }

    /// [`Tree::q`] of node `i`'s edge keyed `key` in Q16 (saturated to
    /// `i64`), or 0 when the node has no such edge: `Outcome::root_q`.
    pub fn q_of(&self, i: u32, key: EdgeKey) -> i64 {
        self.edges_of(i)
            .find(|&e| self.edges[e as usize].key == key)
            .map_or(0, |e| {
                let q = self.q(i, e);
                i64::try_from(q).unwrap_or(if q < 0 { i64::MIN } else { i64::MAX })
            })
    }

    /// Edge `e`'s PUCT score at node `i`, with `a` edges available and the
    /// available edges' values spanning `lo..=hi`: the value is rescaled to
    /// that span (`0..=ONE`) before the exploration term is added. `psum`
    /// is the available edges' priors summed ([`Tree::prior_of`]), read only
    /// with priors on.
    pub fn score(&self, i: u32, e: u32, a: usize, lo: i128, hi: i128, psum: i128) -> i128 {
        let q = if hi > lo { self.play_q(i, e) } else { 0 };
        self.score_with_q(e, q, a, lo, hi, psum)
    }

    #[inline]
    fn score_with_q(&self, e: u32, play_q: i128, a: usize, lo: i128, hi: i128, psum: i128) -> i128 {
        let edge = &self.edges[e as usize];
        let q = if hi > lo {
            (play_q - lo) * ONE / (hi - lo)
        } else {
            0
        };
        let p = if self.priors && psum > 0 {
            self.prior_of(e, a) * ONE / psum
        } else {
            ONE / a.max(1) as i128
        };
        let root = i128::from(isqrt(u64::from(edge.avail) << 16));
        q + self.cpuct * p * root / ((1 + i128::from(edge.n)) * ONE * 256)
    }

    /// Edge `e`'s prior weight with `a` edges available: its prior, or the
    /// uniform share `ONE / a` when it has none.
    pub fn prior_of(&self, e: u32, a: usize) -> i128 {
        match self.edges[e as usize].prior {
            0 => ONE / a.max(1) as i128,
            p => i128::from(p),
        }
    }

    /// PUCT over `avail` (edges of node `i`, in candidate order): the highest
    /// score, ties to the first.
    pub fn select(&self, i: u32, avail: &[u32]) -> Option<u32> {
        let a = avail.len();
        let (mut lo, mut hi) = (i128::MAX, i128::MIN);
        let mut psum = 0;
        let mut qs = [0i128; MAX_CANDIDATES];
        for (idx, &e) in avail.iter().enumerate() {
            let q = self.play_q(i, e);
            if let Some(slot) = qs.get_mut(idx) {
                *slot = q;
            }
            lo = lo.min(q);
            hi = hi.max(q);
            if self.priors {
                psum += self.prior_of(e, a);
            }
        }
        let mut best: Option<(i128, u32)> = None;
        for (idx, &e) in avail.iter().enumerate() {
            let q = if hi > lo {
                qs.get(idx).copied().unwrap_or_else(|| self.play_q(i, e))
            } else {
                0
            };
            let s = self.score_with_q(e, q, a, lo, hi, psum);
            if best.is_none_or(|(b, _)| s > b) {
                best = Some((s, e));
            }
        }
        best.map(|(_, e)| e)
    }

    /// Max-n backup: `v` is added to node `i` and every node above it, each
    /// `visits += 1`, and each edge on the way `n += 1`.
    pub fn backup(&mut self, mut i: u32, v: &[i64; SEATS]) {
        loop {
            let n = &mut self.nodes[i as usize];
            n.visits += 1;
            let (parent, via) = (n.parent, n.via);
            for (s, x) in self.sums[i as usize].iter_mut().zip(v) {
                *s += x;
            }
            if parent == NONE {
                return;
            }
            self.edges[via as usize].n += 1;
            i = parent;
        }
    }

    /// Max-n backup over a path: `path` lists `(node, edge)`, the edge taken
    /// out of each node from the root down; every node on it takes `v` and one
    /// visit, every edge one count, and `leaf` (the node the world reached
    /// when it was not already on the path) takes `v` and one visit too.
    ///
    /// This is [`Tree::backup`] with the path given rather than read from
    /// `parent`/`via`: a shared node has more than one parent, so those two
    /// fields cannot name the simulation's way through it. With no
    /// transposition linked, the two add the same bytes to the same nodes.
    pub fn backup_path(&mut self, path: &[(u32, u32)], leaf: Option<u32>, v: &[i64; SEATS]) {
        for &(_, e) in path {
            self.edges[e as usize].n += 1;
        }
        for &(n, _) in path {
            self.take(n, v);
        }
        if let Some(c) = leaf {
            self.take(c, v);
        }
    }

    /// One visit of node `i` with `v`: `visits += 1` and the value added.
    fn take(&mut self, i: u32, v: &[i64; SEATS]) {
        self.nodes[i as usize].visits += 1;
        for (s, x) in self.sums[i as usize].iter_mut().zip(v) {
            *s += x;
        }
    }

    /// Backup through edge `e` of node `i` with no child to add to: the edge
    /// counts the simulation and the path from `i` up takes the value.
    pub fn backup_edge(&mut self, i: u32, e: u32, v: &[i64; SEATS]) {
        self.edges[e as usize].n += 1;
        self.backup(i, v);
    }
}

/// The integer square root: the largest `r` with `r * r <= x`.
#[inline]
pub const fn isqrt(x: u64) -> u64 {
    x.isqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A root for seat 0 with three edges, the first two scored at 0.50 and
    /// 0.40 of the pot and the third never tried.
    fn half_tried() -> (Tree, [u32; 3]) {
        let mut t = Tree::new();
        t.reserve(8);
        let r = t.add(0, 0, NONE, NONE).expect("root");
        let mut e = [0u32; MAX_CANDIDATES];
        for v in [32_768i64, 26_214] {
            t.visit(r, (1..=3).map(EdgeKey), MAX_CANDIDATES, &mut e);
            let i = usize::from(v != 32_768);
            let c = t.add(0, 0, r, e[i]).expect("child");
            t.backup(c, &[v, 65_536 - v, 0, 0]);
        }
        t.visit(r, (1..=3).map(EdgeKey), MAX_CANDIDATES, &mut e);
        (t, [e[0], e[1], e[2]])
    }

    #[test]
    fn first_play_reduction_delays_an_untried_edge_and_leaves_root_q() {
        let (mut t, e) = half_tried();
        t.set_cpuct(1 << 12);
        let q = |t: &Tree| [1, 2, 3].map(|k| t.q_of(0, EdgeKey(k)));
        let before = q(&t);
        assert_eq!(before, [32_768, 26_214, 29_491]);
        let plain = e.map(|x| t.score(0, x, 3, 26_214, 32_768, 0));
        t.set_cpuct(3 << 16);
        assert_eq!(t.select(0, &e), Some(e[2]), "off, the untried edge is next");
        t.set_fpu(6_554);
        assert_eq!(t.select(0, &e), Some(e[0]), "0.1 below the mean it waits");
        assert_eq!(q(&t), before, "root_q never reads it");
        assert_eq!(t.play_q(0, e[0]), 32_768, "a scored edge keeps its value");
        t.set_fpu(1 << 16);
        assert_eq!(t.play_q(0, e[2]), 0, "never below 0");
        t.set_fpu(0);
        t.set_cpuct(1 << 12);
        assert_eq!(e.map(|x| t.score(0, x, 3, 26_214, 32_768, 0)), plain);
    }

    #[test]
    fn first_play_reduction_comes_off_a_paranoid_nodes_own_value() {
        let (mut t, e) = half_tried();
        t.set_paranoid(Some(1));
        t.set_fpu(6_554);
        // Seat 1 holds 0.55 on average, so the node reads 0.45, less 0.10.
        assert_eq!(t.q(0, e[2]), 65_536 - 36_045);
        assert_eq!(t.play_q(0, e[2]), 65_536 - 36_045 - 6_554);
    }

    #[test]
    fn isqrt_is_the_floor_root() {
        let ref_u128 = |x: u64| -> u64 {
            if x < 2 {
                return x;
            }
            let mut r = 1u128 << (32 - x.leading_zeros() / 2);
            let x128 = u128::from(x);
            loop {
                let next = (r + x128 / r) / 2;
                if next >= r {
                    break;
                }
                r = next;
            }
            r as u64
        };
        for x in 0..20_000u64 {
            let r = isqrt(x);
            assert!(r * r <= x && (r + 1) * (r + 1) > x, "{x}: {r}");
            assert_eq!(r, ref_u128(x), "mismatch at {x}");
        }
        for shift in 0..64u32 {
            let base = 1u64 << shift;
            for x in [base.saturating_sub(1), base, base.saturating_add(1)] {
                assert_eq!(isqrt(x), ref_u128(x), "power-of-two mismatch at {x}");
            }
        }
        for avail in [1u64, 2, 7, 64, 1024, 65_535, u64::from(u32::MAX)] {
            let x = avail << 16;
            assert_eq!(isqrt(x), ref_u128(x), "avail mismatch at {avail}");
        }
        assert_eq!(isqrt(u64::from(u32::MAX) << 16), 16_777_215);
        assert_eq!(isqrt(u64::MAX - 1), ref_u128(u64::MAX - 1));
        assert_eq!(isqrt(u64::MAX), ref_u128(u64::MAX));
    }

    #[test]
    fn select_matches_score_over_all_edges() {
        let (mut t, e) = half_tried();
        for (priors, fpu) in [(false, 0), (false, 6_554), (true, 0), (true, 16_384)] {
            t.set_priors(priors);
            t.set_fpu(fpu);
            let lo = e.iter().map(|&x| t.play_q(0, x)).min().unwrap();
            let hi = e.iter().map(|&x| t.play_q(0, x)).max().unwrap();
            let psum: i128 = if priors {
                e.iter().map(|&x| t.prior_of(x, e.len())).sum()
            } else {
                0
            };
            let best = e
                .iter()
                .map(|&x| t.score(0, x, e.len(), lo, hi, psum))
                .max()
                .unwrap();
            let first = e
                .iter()
                .copied()
                .find(|&x| t.score(0, x, e.len(), lo, hi, psum) == best);
            assert_eq!(t.select(0, &e), first);
        }
    }
}
