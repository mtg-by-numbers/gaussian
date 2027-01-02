//! `gx-core::control::combat::solver`: requirement maximum and extendability
//! tests for declare blockers (CR 509.1b, 509.1c, 702.111b).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) ("Requirement
//! maximum"); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).
//!
//! When active block requirements exist (`BlockRequire`, `BeBlockedRequire`,
//! `LureRequire`), [`BlockProblem`] models the defending seat's remaining
//! blockers and attackers as a bipartite flow network in `Scratch`'s
//! `FlowNode` and `FlowArc` buffers (D2, zero allocation). Each legal
//! tax-free pair carries cost `-k` for the `k` requirement units it obeys;
//! attackers with a lower bound (owed menace = 1, active fresh menace = 2)
//! carry penalty `-BIG` on their first `lb` units so successive shortest
//! paths either saturates every lower bound or detects infeasibility. The
//! exact requirement maximum `M` is the best reward across the `2^k` active/
//! inactive choices for requirement-touched fresh menace attackers.

use gx_state::store::d10_combat::{FlowArc, FlowNode};

use super::Unit;
use super::checks::Active;

mod by_some;
mod company;
mod once;
use by_some::{BySome, solve_branch};
use company::Together;
use once::Once;

/// Most blockers or attackers modeled in one seat's block flow.
pub(super) const MAX_SIDE: usize = 48;
/// Most requirement-touched fresh menace attackers branched on (`2^10 = 1024`).
const MAX_BRANCH: usize = 10;
/// Cap on per-creature requirement weight so total real reward stays below [`BIG`].
const MAX_WEIGHT: u16 = 16;
/// Lower-bound penalty: strictly larger than the sum of all real rewards.
const BIG: i16 = 4096;
/// Sentinel for no arc in a node's adjacency list or predecessor link.
const NO_ARC: u16 = u16::MAX;
/// Unreachable distance in shortest-path search.
const INF: i32 = i32::MAX / 4;
/// Source node index.
const SRC: u16 = 0;
/// Sink node index.
const SNK: u16 = 1;
/// Ring-buffer capacity for SPFA (`> 2 + 2 * MAX_SIDE + MAX_SIDE + by_some::MOST`).
const QUEUE_CAP: usize = 256;

/// Whether attacking `target` with `slot` is extendable (CR 508.1c, 508.1d).
/// Attack requirements are independent per creature today and checked in
/// [`super::require`] and [`super::attack`].
pub const fn attack_extendable(_slot: u16, _target: u32) -> bool {
    true
}

/// Whether blocking `row` with `slot` is extendable when no block
/// requirement is active (CR 509.1b).
pub const fn block_extendable(_slot: u16, _row: u32) -> bool {
    true
}

/// One defending seat's block-requirement instance (CR 509.1c).
#[derive(Clone)]
pub(super) struct BlockProblem {
    nb: usize,
    na: usize,
    b_slot: [u16; MAX_SIDE],
    blk_req: [u16; MAX_SIDE],
    b_cap: [u16; MAX_SIDE],
    a_row: [u16; MAX_SIDE],
    att_rew: [u16; MAX_SIDE],
    /// What the second creature more obeys beside [`Self::att_rew`] of the first (CR 509.1c): never
    /// more than it, so the flow takes the first unit first.
    att_rew_2: [u16; MAX_SIDE],
    /// The attackers that must be blocked by a creature of some kind (CR 509.1c).
    by_some: BySome,
    /// The attackers that must be blocked by exactly one creature (CR 509.1c).
    once: Once,
    /// Lure requirement weight for legal pair `(b_idx, a_idx)` (CR 509.1c),
    /// per pair so filtered lures (`Check::by`) compel only matching blockers.
    pair_lure: [[u8; MAX_SIDE]; MAX_SIDE],
    a_owed_min: [u8; MAX_SIDE],
    a_fresh_min: [u8; MAX_SIDE],
    /// Remaining `Kind::MaxBlockers` capacity for attacker `j` (`u16::MAX` when uncapped).
    a_cap: [u16; MAX_SIDE],
    /// Bit `j` set iff blocker `i` can legally block attacker `j` (`pair_may_block`).
    legal: [u64; MAX_SIDE],
    /// Bit `j` set iff blocker `i` can block attacker `j` with zero block cost (CR 509.1c).
    free: [u64; MAX_SIDE],
    /// What checks say of who may block together (CR 509.1b).
    together: Option<Together>,
}

impl BlockProblem {
    /// Empty problem.
    pub(super) const fn empty() -> Self {
        Self {
            nb: 0,
            na: 0,
            b_slot: [0; MAX_SIDE],
            blk_req: [0; MAX_SIDE],
            b_cap: [1; MAX_SIDE],
            a_row: [0; MAX_SIDE],
            att_rew: [0; MAX_SIDE],
            att_rew_2: [0; MAX_SIDE],
            by_some: BySome::NONE,
            once: Once::NONE,
            pair_lure: [[0; MAX_SIDE]; MAX_SIDE],
            a_owed_min: [0; MAX_SIDE],
            a_fresh_min: [0; MAX_SIDE],
            a_cap: [u16::MAX; MAX_SIDE],
            legal: [0; MAX_SIDE],
            free: [0; MAX_SIDE],
            together: None,
        }
    }

    /// Adds a remaining candidate blocker `u`; returns its index if it fits.
    pub(super) fn push_blocker(&mut self, u: &Unit, active: &Active) -> Option<usize> {
        let i = self.nb;
        if i >= MAX_SIDE {
            return None;
        }
        if let Some(s) = self.b_slot.get_mut(i) {
            *s = u.obj.slot;
        }
        if let Some(r) = self.blk_req.get_mut(i) {
            *r = active.block_req(u).min(MAX_WEIGHT);
        }
        if let Some(c) = self.b_cap.get_mut(i) {
            *c = 1;
        }
        self.nb += 1;
        Some(i)
    }

    /// Sets remaining block capacity for blocker `b_idx` (`already`: clear its own block req).
    pub(super) fn set_blocker_cap(&mut self, b_idx: usize, cap: u16, already: bool) {
        if let Some(c) = self.b_cap.get_mut(b_idx) {
            *c = cap;
        }
        if already && let Some(r) = self.blk_req.get_mut(b_idx) {
            *r = 0;
        }
    }

    /// Combatant row of attacker `a_idx`.
    pub(super) fn attacker_row(&self, a_idx: usize) -> Option<usize> {
        (a_idx < self.na)
            .then(|| self.a_row.get(a_idx).copied().map(usize::from))
            .flatten()
    }

    /// Adds a live attacker at combatant row `row` with `(total, declared)`
    /// existing blockers and minimum-blocker floor `min` (`0` or `>= 2`).
    pub(super) fn push_attacker(
        &mut self,
        row: usize,
        a: &Unit,
        counts: (usize, usize),
        min: u8,
        active: &Active,
    ) -> Option<usize> {
        let j = self.na;
        if j >= MAX_SIDE {
            return None;
        }
        let min = usize::from(if min >= 2 { min } else { 0 });
        if let Some(r) = self.a_row.get_mut(j) {
            *r = row as u16;
        }
        if let Some(w) = self.att_rew.get_mut(j) {
            // CR 509.1c: "must be blocked if able" is already satisfied once >= 1 blocker exists.
            let (one, two) = active.be_blocked_req(a);
            let (one, two) = (one.min(MAX_WEIGHT), two.min(one).min(MAX_WEIGHT));
            let (first, second) = match counts.0 {
                0 => (one, two),
                1 => (two, 0),
                _ => (0, 0),
            };
            *w = first;
            if let Some(w) = self.att_rew_2.get_mut(j) {
                *w = second;
            }
        }
        // One creature never obeys it where two must block.
        if min == 0 {
            let once = active.once_req(a).min(MAX_WEIGHT);
            self.once.push(j, once, counts.0);
        }
        if let Some(o) = self.a_owed_min.get_mut(j) {
            *o = if counts.1 > 0 && min > counts.0 {
                (min - counts.0).min(usize::from(u8::MAX)) as u8
            } else {
                0
            };
        }
        if let Some(f) = self.a_fresh_min.get_mut(j) {
            *f = if counts.1 == 0 && min > counts.0 + 1 {
                (min - counts.0).min(usize::from(u8::MAX)) as u8
            } else {
                0
            };
        }
        self.na += 1;
        Some(j)
    }

    /// Sets remaining `Kind::MaxBlockers` capacity for attacker `a_idx`.
    pub(super) fn set_attacker_cap(&mut self, a_idx: usize, cap: u16) {
        if let Some(c) = self.a_cap.get_mut(a_idx) {
            *c = cap;
        }
    }

    /// Records legal pair `(b_idx, a_idx)`, whether its block cost is zero,
    /// and how many lure checks (`Kind::LureRequire`) compel `b_idx` to block
    /// `a_idx` (CR 509.1c).
    pub(super) fn set_edge(&mut self, b_idx: usize, a_idx: usize, is_free: bool, lure: u16) {
        if a_idx >= MAX_SIDE {
            return;
        }
        let bit = 1u64 << a_idx;
        if let Some(m) = self.legal.get_mut(b_idx) {
            *m |= bit;
        }
        if is_free && let Some(m) = self.free.get_mut(b_idx) {
            *m |= bit;
        }
        if let Some(dst) = self.pair_lure.get_mut(b_idx).and_then(|r| r.get_mut(a_idx)) {
            *dst = lure.min(MAX_WEIGHT) as u8;
        }
    }

    /// Lure requirement weight for pair `(b_idx, a_idx)`.
    fn pair_lure(&self, b_idx: usize, a_idx: usize) -> u8 {
        self.pair_lure
            .get(b_idx)
            .and_then(|r| r.get(a_idx))
            .copied()
            .unwrap_or(0)
    }

    /// Blocker index for `slot`.
    pub(super) fn blocker_index(&self, slot: u16) -> Option<usize> {
        self.b_slot.iter().take(self.nb).position(|&s| s == slot)
    }

    /// Attacker index for combatant `row`.
    pub(super) fn attacker_index(&self, row: usize) -> Option<usize> {
        let r16 = u16::try_from(row).ok()?;
        self.a_row.iter().take(self.na).position(|&r| r == r16)
    }

    /// Whether blocker `b_idx` may legally block attacker `a_idx` (`pair_may_block`).
    pub(super) fn is_legal(&self, b_idx: usize, a_idx: usize) -> bool {
        a_idx < MAX_SIDE
            && self
                .legal
                .get(b_idx)
                .is_some_and(|&m| m & (1u64 << a_idx) != 0)
    }

    /// Whether blocker `b_idx` may block attacker `a_idx`, but only for a cost.
    pub(super) fn is_taxed(&self, b_idx: usize, a_idx: usize) -> bool {
        let free = self.free.get(b_idx).copied().unwrap_or(0);
        self.is_legal(b_idx, a_idx) && free & (1u64 << a_idx) == 0
    }

    /// Direct requirement gain of declaring `(b_idx, a_idx)` (CR 509.1c).
    fn gain(&self, b_idx: usize, a_idx: usize) -> i32 {
        let br = self.blk_req.get(b_idx).copied().unwrap_or(0);
        let lr = self.pair_lure(b_idx, a_idx);
        let ar = self.att_rew.get(a_idx).copied().unwrap_or(0);
        i32::from(br)
            + i32::from(lr)
            + i32::from(ar)
            + self.by_some.gain(b_idx, a_idx)
            + self.once.gain(a_idx)
    }

    /// Maximum additional tax-free requirements obeyable across `2^k` fresh
    /// menace branches (CR 509.1c, 702.111b), excluding `skip_mask`. Returns
    /// `None` if owed menace or `MaxBlockers` capacities cannot be satisfied.
    pub(super) fn max_reward(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        skip_mask: u64,
        extra_a: Option<usize>,
    ) -> Option<i32> {
        if let Some(t) = &self.together {
            return self.together(nodes, arcs, t, (skip_mask, None, extra_a, None));
        }
        self.max_reward_with(nodes, arcs, skip_mask, None, extra_a, true)
    }

    /// Like [`Self::max_reward`], but allows only tax-free completions even for half-made
    /// minimum-blocker attackers (CR 509.1c-d: never forces paying when a free completion exists).
    pub(super) fn max_reward_free(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        skip_mask: u64,
        extra_a: Option<usize>,
    ) -> Option<i32> {
        if let Some(t) = &self.together {
            return self.together(nodes, arcs, t, (skip_mask, None, extra_a, None));
        }
        self.max_reward_with(nodes, arcs, skip_mask, None, extra_a, false)
    }

    fn max_reward_with(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        skip_mask: u64,
        extra_b: Option<usize>,
        extra_a: Option<usize>,
        allow_taxed_owed: bool,
    ) -> Option<i32> {
        let (branch, n_branch) = self.menace_branches(skip_mask, 0, extra_a);
        let cases = 1u32 << n_branch;
        let mut best: Option<i32> = None;
        for mask in 0..cases {
            let mut active_menace = 0u64;
            for (k, &j) in branch.iter().take(n_branch).enumerate() {
                if mask & (1u32 << k) != 0 {
                    active_menace |= 1u64 << j;
                }
            }
            let fixed = (extra_b, extra_a);
            if let Some(v) = solve_branch(
                self,
                nodes,
                arcs,
                (skip_mask, None),
                fixed,
                active_menace,
                allow_taxed_owed,
            ) {
                best = Some(best.map_or(v, |b| b.max(v)));
            }
        }
        best
    }

    /// Whether declaring `(b_idx, a_idx)` is extendable to a legal block
    /// declaration obeying at least `base_m` requirement units (CR 509.1c).
    pub(super) fn extendable(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        base_m: i32,
        b_idx: usize,
        a_idx: usize,
    ) -> bool {
        self.extendable_excluding(nodes, arcs, base_m, 0, b_idx, a_idx)
    }

    /// Whether `(b_idx, a_idx)` is extendable while excluding `skip_mask` (CR 509.1c).
    pub(super) fn extendable_excluding(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        base_m: i32,
        skip_mask: u64,
        b_idx: usize,
        a_idx: usize,
    ) -> bool {
        if b_idx >= MAX_SIDE {
            return false;
        }
        let (mask, extra_b) = if self.b_cap.get(b_idx).copied().unwrap_or(1) > 1 {
            (skip_mask, Some(b_idx))
        } else {
            (skip_mask | (1u64 << b_idx), None)
        };
        let blocked;
        let after = if self.by_some.gain(b_idx, a_idx) == 0 {
            self
        } else {
            blocked = self.obeyed_by(b_idx, a_idx);
            &blocked
        };
        let rest = match &after.together {
            Some(t) => after.together(nodes, arcs, t, (mask, extra_b, Some(a_idx), Some(b_idx))),
            None => after.max_reward_with(nodes, arcs, mask, extra_b, Some(a_idx), true),
        };
        rest.is_some_and(|rem| self.gain(b_idx, a_idx) + rem >= base_m)
    }

    /// Whether excluding `b_idx` on top of `skip_mask` still obeys `>= base_m`.
    pub(super) fn can_skip_blocker(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        base_m: i32,
        skip_mask: u64,
        b_idx: usize,
    ) -> bool {
        b_idx >= MAX_SIDE
            || self
                .max_reward(nodes, arcs, skip_mask | (1u64 << b_idx), None)
                .is_some_and(|rem| rem >= base_m)
    }

    /// Whether fresh minimum-blocker attacker `j` is touched by a requirement and has at least `need` free blockers.
    fn fresh_menace_branch(&self, j: usize, need: usize, skip_mask: u64, force: u64) -> bool {
        if need < 2 || usize::from(self.a_cap.get(j).copied().unwrap_or(u16::MAX)) < need {
            return false;
        }
        let bit = 1u64 << j;
        let mut free_cnt = 0usize;
        let mut touched = self.att_rew.get(j).copied().unwrap_or(0) > 0 || self.by_some.about(j);
        for i in 0..self.nb {
            if skip_mask & (1u64 << i) == 0 && self.free.get(i).copied().unwrap_or(0) & bit != 0 {
                free_cnt += 1;
                touched |= self.blk_req.get(i).copied().unwrap_or(0) > 0
                    || self.pair_lure(i, j) > 0
                    || force & (1u64 << i) != 0;
            }
        }
        touched && free_cnt >= need
    }

    /// Fresh minimum-blocker attackers touched by a requirement with enough capacity and free blockers.
    fn menace_branches(
        &self,
        skip_mask: u64,
        force: u64,
        extra_a: Option<usize>,
    ) -> ([usize; MAX_BRANCH], usize) {
        let mut out = [0usize; MAX_BRANCH];
        let mut n = 0usize;
        for j in 0..self.na {
            if n >= MAX_BRANCH {
                break;
            }
            let need = usize::from(self.a_fresh_min.get(j).copied().unwrap_or(0));
            let branch = (self.once.asks(j) && self.draws_more(j, skip_mask, force, extra_a))
                || (extra_a != Some(j) && self.fresh_menace_branch(j, need, skip_mask, force));
            if branch && let Some(dst) = out.get_mut(n) {
                *dst = j;
                n += 1;
            }
        }
        (out, n)
    }
}

/// Flow graph state inside `Scratch`'s `nodes` and `arcs`.
struct Graph<'a> {
    nodes: &'a mut [FlowNode],
    arcs: &'a mut [FlowArc],
    n_nodes: usize,
    n_arcs: usize,
}

impl<'a> Graph<'a> {
    fn new(nodes: &'a mut [FlowNode], arcs: &'a mut [FlowArc], n_nodes: usize) -> Option<Self> {
        if n_nodes > nodes.len() {
            return None;
        }
        for node in nodes.iter_mut().take(n_nodes) {
            *node = FlowNode {
                dist: INF,
                potential: 0,
                first: NO_ARC,
                prev: NO_ARC,
            };
        }
        Some(Self {
            nodes,
            arcs,
            n_nodes,
            n_arcs: 0,
        })
    }

    /// One more node, if there is room.
    fn add_node(&mut self) -> Option<u16> {
        let at = self.n_nodes;
        *self.nodes.get_mut(at)? = FlowNode {
            dist: INF,
            potential: 0,
            first: NO_ARC,
            prev: NO_ARC,
        };
        self.n_nodes += 1;
        Some(at as u16)
    }

    fn add_edge(&mut self, u: u16, v: u16, cap: u16, cost: i16) -> bool {
        let e = self.n_arcs;
        let rev = e + 1;
        if rev >= self.arcs.len() || cap == 0 {
            return cap == 0;
        }
        let u_first = self.nodes.get(usize::from(u)).map_or(NO_ARC, |n| n.first);
        let v_first = self.nodes.get(usize::from(v)).map_or(NO_ARC, |n| n.first);
        if let Some(a) = self.arcs.get_mut(e) {
            *a = FlowArc {
                to: v,
                next: u_first,
                rev: rev as u16,
                cap,
                flow: 0,
                cost,
            };
        }
        if let Some(a) = self.arcs.get_mut(rev) {
            *a = FlowArc {
                to: u,
                next: v_first,
                rev: e as u16,
                cap: 0,
                flow: 0,
                cost: cost.saturating_neg(),
            };
        }
        if let Some(n) = self.nodes.get_mut(usize::from(u)) {
            n.first = e as u16;
        }
        if let Some(n) = self.nodes.get_mut(usize::from(v)) {
            n.first = rev as u16;
        }
        self.n_arcs += 2;
        true
    }

    /// Runs SPFA from `SRC` and returns `dist[SNK]` if negative, else `None`.
    fn spfa(&mut self) -> Option<i32> {
        for n in self.nodes.iter_mut().take(self.n_nodes) {
            n.dist = INF;
            n.prev = NO_ARC;
        }
        if let Some(s) = self.nodes.get_mut(usize::from(SRC)) {
            s.dist = 0;
        }
        let mut q = [0u16; QUEUE_CAP];
        let mut in_q = [false; QUEUE_CAP];
        let (mut head, mut tail) = (0usize, 1usize);
        if let Some(x) = q.first_mut() {
            *x = SRC;
        }
        if let Some(b) = in_q.first_mut() {
            *b = true;
        }
        while head != tail {
            let u = q.get(head).copied().unwrap_or(0);
            head = (head + 1) & (QUEUE_CAP - 1);
            if let Some(b) = in_q.get_mut(usize::from(u)) {
                *b = false;
            }
            self.relax_from(u, &mut q, &mut in_q, &mut tail);
        }
        let d = self.nodes.get(usize::from(SNK)).map_or(INF, |n| n.dist);
        (d < 0).then_some(d)
    }

    fn relax_from(
        &mut self,
        u: u16,
        q: &mut [u16; QUEUE_CAP],
        in_q: &mut [bool; QUEUE_CAP],
        tail: &mut usize,
    ) {
        let du = self.nodes.get(usize::from(u)).map_or(INF, |n| n.dist);
        let mut e = self.nodes.get(usize::from(u)).map_or(NO_ARC, |n| n.first);
        while e != NO_ARC {
            let Some(arc) = self.arcs.get(usize::from(e)).copied() else {
                break;
            };
            if arc.cap > 0 {
                let v = usize::from(arc.to);
                let nd = du.saturating_add(i32::from(arc.cost));
                if let Some(nv) = self.nodes.get_mut(v)
                    && nd < nv.dist
                {
                    nv.dist = nd;
                    nv.prev = e;
                    if let Some(flag) = in_q.get_mut(v)
                        && !*flag
                    {
                        *flag = true;
                        if let Some(slot) = q.get_mut(*tail) {
                            *slot = arc.to;
                        }
                        *tail = (*tail + 1) & (QUEUE_CAP - 1);
                    }
                }
            }
            e = arc.next;
        }
    }

    /// Augments 1 unit of flow along the shortest `SRC -> SNK` path.
    fn augment(&mut self) -> bool {
        let mut cur = SNK;
        for _ in 0..self.n_nodes {
            if cur == SRC {
                return true;
            }
            let e = self.nodes.get(usize::from(cur)).map_or(NO_ARC, |n| n.prev);
            if e == NO_ARC {
                return false;
            }
            let rev = self.arcs.get(usize::from(e)).map_or(NO_ARC, |a| a.rev);
            if let Some(a) = self.arcs.get_mut(usize::from(e)) {
                a.cap = a.cap.saturating_sub(1);
                if e & 1 == 0 {
                    a.flow = a.flow.saturating_add(1);
                }
            }
            if let Some(r) = self.arcs.get_mut(usize::from(rev)) {
                r.cap = r.cap.saturating_add(1);
                if e & 1 != 0 {
                    r.flow = r.flow.saturating_sub(1);
                }
                cur = r.to;
            } else {
                return false;
            }
        }
        false
    }
}

/// Attacker `j`'s lower bound, active status, and remaining attacker reward in one branch.
fn attacker_state(
    prob: &BlockProblem,
    j: usize,
    extra_a: Option<usize>,
    active_menace: u64,
) -> (u16, bool, (i16, i16)) {
    let owed = u16::from(prob.a_owed_min.get(j).copied().unwrap_or(0));
    let fresh = u16::from(prob.a_fresh_min.get(j).copied().unwrap_or(0));
    // Fits: both are capped at MAX_WEIGHT (16) in `push_attacker`.
    let first = prob.att_rew.get(j).copied().unwrap_or(0) as i16;
    let second = prob.att_rew_2.get(j).copied().unwrap_or(0) as i16;
    if extra_a == Some(j) {
        if fresh >= 2 {
            return (fresh - 1, true, (second, 0));
        }
        return (owed.saturating_sub(1), true, (second, 0));
    }
    if owed > 0 {
        return (owed, true, (first, second));
    }
    if fresh >= 2 {
        if active_menace & (1u64 << j) != 0 {
            return (fresh, true, (first, second));
        }
        return (0, false, (0, 0));
    }
    (0, true, (first, second))
}

/// Remaining sink capacity for attacker `j` under `MaxBlockers`, or `None` if
/// `extra_a == Some(j)` exceeds `a_cap[j]` or `lb > rem_cap`.
fn attacker_cap(prob: &BlockProblem, j: usize, extra_a: Option<usize>, lb: u16) -> Option<u16> {
    let cap = prob.a_cap.get(j).copied().unwrap_or(u16::MAX);
    let rem = if extra_a == Some(j) {
        cap.checked_sub(1)?
    } else {
        cap
    };
    (lb <= rem).then_some(rem)
}

/// [`solve_branch`] with a node for each of [`BySome`] as it stands.
fn solve_apart(
    prob: &BlockProblem,
    nodes: &mut [FlowNode],
    arcs: &mut [FlowArc],
    (skip_mask, chosen): (u64, Option<&mut u64>),
    (extra_b, extra_a): (Option<usize>, Option<usize>),
    active_menace: u64,
    allow_taxed_owed: bool,
) -> Option<i32> {
    let force = chosen.as_deref().copied().unwrap_or(0);
    let mut g = Graph::new(nodes, arcs, 2 + prob.nb + prob.na)?;
    let cap_max = u16::try_from(prob.nb).unwrap_or(u16::MAX);
    let mut once_lost = 0i32;
    let mut sum_lb = add_source_arcs(&mut g, prob, skip_mask, force, extra_b)?;

    for j in 0..prob.na {
        let (lb, active, att_rew) = attacker_state(prob, j, extra_a, active_menace);
        let rem_cap = attacker_cap(prob, j, extra_a, lb)?;
        let more = active_menace & (1u64 << j) != 0;
        let (one, lost) = prob.once.of(j, extra_a == Some(j), more);
        if one.is_some_and(|(cap, _)| cap < lb) {
            return None;
        }
        once_lost += lost;
        let rem_cap = one.map_or(rem_cap, |(cap, _)| cap.min(rem_cap));
        let att_rew = (att_rew.0 + one.map_or(0, |(_, w)| w), att_rew.1);
        if !active {
            continue;
        }
        sum_lb += i32::from(lb);
        let sink_cap = cap_max.min(rem_cap);
        if sink_cap == 0 {
            continue;
        }
        let a_node = (2 + prob.nb + j) as u16;
        // CR 509.1c-d: a half-made block of a taxed min-2 attacker may be completed with taxed
        // partners (up to `lb`), while fresh attackers never use taxed edges.
        // Engine point (CR 509.1c-d): wrong, a half-made taxed min-2 attacker needs free partners.
        let taxed_lb = (allow_taxed_owed
            && lb > 0
            && (extra_a == Some(j) || prob.a_owed_min.get(j).copied().unwrap_or(0) > 0)
            && !gx_state::mutant::on("taxed-min-needs-free-partner"))
        .then_some(lb);
        if !add_sink_arcs(&mut g, a_node, lb, att_rew, sink_cap)
            || !add_pair_arcs(&mut g, prob, j, a_node, skip_mask, (extra_b, extra_a))
            || (taxed_lb.is_some_and(|cap| {
                !add_taxed_owed_arcs(
                    &mut g,
                    prob,
                    (j, a_node, cap),
                    skip_mask,
                    (extra_b, extra_a),
                )
            }))
            || (prob.by_some)
                .add_arcs(&mut g, prob, (j, a_node), skip_mask, (extra_b, extra_a))
                .is_none()
        {
            return None;
        }
    }

    let mut total_cost = 0i32;
    while let Some(d) = g.spfa() {
        if !g.augment() {
            break;
        }
        total_cost += d;
    }

    let sat_lb: i32 = g
        .arcs
        .iter()
        .take(g.n_arcs)
        .enumerate()
        .filter(|&(idx, a)| idx & 1 == 0 && a.cost <= -BIG)
        .map(|(_, a)| i32::from(a.flow))
        .sum();
    if sat_lb < sum_lb {
        return None;
    }
    if let Some(chosen) = chosen {
        *chosen = company::sources(&g);
    }
    Some(-(total_cost + sum_lb * i32::from(BIG)) - once_lost)
}

/// The arcs from the source to each blocker not in `skip_mask`: how many of them `force` names, which
/// must block. `None` when the graph has no more room.
#[inline]
fn add_source_arcs(
    g: &mut Graph<'_>,
    prob: &BlockProblem,
    skip_mask: u64,
    force: u64,
    extra_b: Option<usize>,
) -> Option<i32> {
    let mut sum_lb = 0i32;
    for i in 0..prob.nb {
        if skip_mask & (1u64 << i) != 0 {
            continue;
        }
        let raw_cap = prob.b_cap.get(i).copied().unwrap_or(1);
        let (cap, br) = if extra_b == Some(i) {
            (raw_cap.saturating_sub(1), 0i16)
        } else {
            (raw_cap, prob.blk_req.get(i).copied().unwrap_or(0) as i16)
        };
        let b_node = (2 + i) as u16;
        let forced = force & (1u64 << i) != 0;
        sum_lb += i32::from(forced);
        let first = if forced { -BIG - br } else { -br };
        if cap >= 1 && !g.add_edge(SRC, b_node, 1, first) {
            return None;
        }
        if cap > 1 && !g.add_edge(SRC, b_node, cap - 1, 0) {
            return None;
        }
    }
    Some(sum_lb)
}

fn add_sink_arcs(
    g: &mut Graph<'_>,
    a_node: u16,
    lb: u16,
    (first, second): (i16, i16),
    cap_max: u16,
) -> bool {
    let mut rem = cap_max;
    let mut due = lb;
    // A unit each while it obeys something; then those that are only needed.
    for reward in [first, second].into_iter().filter(|&r| r > 0) {
        if rem == 0 {
            return true;
        }
        let floor = if due > 0 { BIG } else { 0 };
        if !g.add_edge(a_node, SNK, 1, -floor - reward) {
            return false;
        }
        (rem, due) = (rem - 1, due.saturating_sub(1));
    }
    let due = due.min(rem);
    if due > 0 && !g.add_edge(a_node, SNK, due, -BIG) {
        return false;
    }
    rem -= due;
    rem == 0 || g.add_edge(a_node, SNK, rem, 0)
}

fn add_pair_arcs(
    g: &mut Graph<'_>,
    prob: &BlockProblem,
    j: usize,
    a_node: u16,
    skip_mask: u64,
    (extra_b, extra_a): (Option<usize>, Option<usize>),
) -> bool {
    let bit = 1u64 << j;
    for i in 0..prob.nb {
        if skip_mask & (1u64 << i) != 0 || (extra_b == Some(i) && extra_a == Some(j)) {
            continue;
        }
        // One way for each pair. Engine point (CR 509.1a): wrong, a creature that may block two goes
        // both ways, and obeys a lure twice with one block.
        let straight =
            prob.by_some.gain(i, j) == 0 || gx_state::mutant::on("one-block-goes-two-ways");
        if prob.free.get(i).copied().unwrap_or(0) & bit != 0 && straight {
            let b_node = (2 + i) as u16;
            // Fits: `pair_lure` is capped at MAX_WEIGHT (16); `blk_req` sits on SRC->b_node.
            let lr = i16::from(prob.pair_lure(i, j));
            if !g.add_edge(b_node, a_node, 1, -lr) {
                return false;
            }
        }
    }
    true
}

/// Taxed legal partners for a half-made minimum-blocker attacker `j` (CR 509.1c-d): routed
/// through one node of capacity `cap` (`lb`) so taxed edges can complete an owed lower bound
/// without ever adding extra taxed blockers beyond `lb`.
fn add_taxed_owed_arcs(
    g: &mut Graph<'_>,
    prob: &BlockProblem,
    (j, a_node, cap): (usize, u16, u16),
    skip_mask: u64,
    (extra_b, extra_a): (Option<usize>, Option<usize>),
) -> bool {
    let any = (0..prob.nb).any(|i| {
        skip_mask & (1u64 << i) == 0
            && (extra_b != Some(i) || extra_a != Some(j))
            && prob.is_taxed(i, j)
    });
    if !any {
        return true;
    }
    let Some(tax_node) = g.add_node() else {
        return false;
    };
    if !g.add_edge(tax_node, a_node, cap, 0) {
        return false;
    }
    for i in 0..prob.nb {
        if skip_mask & (1u64 << i) != 0 || (extra_b == Some(i) && extra_a == Some(j)) {
            continue;
        }
        if prob.is_taxed(i, j) {
            let b_node = (2 + i) as u16;
            let lr = i16::from(prob.pair_lure(i, j));
            if !g.add_edge(b_node, tax_node, 1, -lr) {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests;
