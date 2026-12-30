//! `gx-core::control::combat::solver::by_some`: attackers that must be blocked by a creature of
//! some kind (CR 509.1c, "must be blocked by an Eldrazi if able").
//!
//! One such creature obeys the requirement and a second adds nothing. So the attacker has a node of
//! its own for it: the creatures of that kind reach the attacker through the node and not straight,
//! and only the first unit through the node has the reward.
//!
//! A creature of two of the kinds obeys both requirements, and goes through one node only. So two
//! requirements that one creature could obey are also asked as one, for what is of both kinds
//! ([`solve_branch`]): the best answer of all of those is the maximum.

use gx_state::store::d10_combat::{FlowArc, FlowNode};

use super::{BlockProblem, Graph, solve_apart};

/// Most requirements of this kind in one seat's block flow, a node each.
const MOST: usize = 16;

/// Most pairs of requirements of different kinds that one creature could obey both of: 64 flows. No
/// attacker has more than one such rule but by several Equipment or Auras that name different kinds.
const PAIRS: usize = 6;

/// `weight` requirements of one kind: the attacker, and a bit for each blocker of the kind.
#[derive(Clone, Copy)]
struct Asks {
    attacker: usize,
    kind: u64,
    weight: i16,
}

/// The requirements that no creature obeys yet.
#[derive(Clone)]
pub(super) struct BySome {
    of: [Asks; MOST],
    n: usize,
}

impl BySome {
    pub(super) const NONE: Self = Self {
        of: [Asks {
            attacker: 0,
            kind: 0,
            weight: 0,
        }; MOST],
        n: 0,
    };

    fn all(&self) -> &[Asks] {
        self.of.get(..self.n).unwrap_or(&[])
    }

    /// The kinds that attacker `a_idx` must be blocked by, one for each requirement.
    #[cfg(test)]
    pub(super) fn asked(&self, a_idx: usize) -> impl Iterator<Item = u64> + '_ {
        { self.all().iter() }
            .filter(move |r| r.attacker == a_idx)
            .flat_map(|r| core::iter::repeat_n(r.kind, r.weight as usize))
    }

    /// Whether one is about attacker `a_idx`.
    pub(super) fn about(&self, a_idx: usize) -> bool {
        self.all().iter().any(|r| r.attacker == a_idx)
    }

    /// How many the block of `a_idx` by `b_idx` obeys.
    pub(super) fn gain(&self, b_idx: usize, a_idx: usize) -> i32 {
        let hit = |r: &&Asks| r.attacker == a_idx && r.kind & (1 << b_idx) != 0;
        { self.all().iter().filter(hit) }
            .map(|r| i32::from(r.weight))
            .sum()
    }

    /// Adds `r`, to one of the same kind if there is one.
    fn add(&mut self, r: Asks) {
        let mut own = self.of.iter_mut().take(self.n);
        if let Some(x) = own.find(|x| (x.attacker, x.kind) == (r.attacker, r.kind)) {
            x.weight += r.weight;
        } else if let Some(x) = self.of.get_mut(self.n) {
            *x = r;
            self.n += 1;
        }
    }

    /// The pairs of requirements that one creature could obey both of, and how many there are.
    fn pairs(&self) -> ([(usize, usize); PAIRS], usize) {
        let (mut out, mut n) = ([(0, 0); PAIRS], 0);
        for (i, r) in self.all().iter().enumerate() {
            for (k, s) in self.all().iter().enumerate().skip(i + 1) {
                if r.attacker == s.attacker
                    && r.kind & s.kind != 0
                    && let Some(x) = out.get_mut(n)
                {
                    *x = (i, k);
                    n += 1;
                }
            }
        }
        (out, n)
    }

    /// The same with each of `pairs` that `mask` has a bit for asked as one, of a creature of both
    /// kinds; `None` when no creature is of all the kinds asked as one.
    fn joined(&self, pairs: &[(usize, usize)], mask: u32) -> Option<Self> {
        let mut of = self.of;
        let mut to: [usize; MOST] = core::array::from_fn(|i| i);
        for (_, &(i, k)) in pairs.iter().enumerate().filter(|(p, _)| mask >> p & 1 != 0) {
            let (into, from) = (*to.get(i)?, *to.get(k)?);
            if into == from {
                continue;
            }
            let gone = *of.get(from)?;
            let r = of.get_mut(into)?;
            r.kind &= gone.kind;
            r.weight += gone.weight;
            of.get_mut(from)?.weight = 0;
            to.iter_mut()
                .filter(|t| **t == from)
                .for_each(|t| *t = into);
        }
        let mut out = Self::NONE;
        for r in of.iter().take(self.n).filter(|r| r.weight != 0) {
            if r.kind == 0 {
                return None;
            }
            out.add(*r);
        }
        Some(out)
    }

    /// Adds the nodes of attacker `j` in `a_node` and their arcs; `None` when the graph has no more
    /// room.
    pub(super) fn add_arcs(
        &self,
        g: &mut Graph<'_>,
        prob: &BlockProblem,
        (j, a_node): (usize, u16),
        skip_mask: u64,
        extra: (Option<usize>, Option<usize>),
    ) -> Option<()> {
        let mut own = [(0u64, 0u16); MOST];
        let mut n = 0;
        for r in self.all().iter().filter(|r| r.attacker == j) {
            let node = g.add_node()?;
            // The first creature through it obeys the requirement; the others only block.
            let made = g.add_edge(node, a_node, 1, -r.weight)
                && g.add_edge(node, a_node, prob.nb as u16, 0);
            made.then_some(())?;
            *own.get_mut(n)? = (r.kind, node);
            n += 1;
        }
        let own = own.get(..n)?;
        for i in (0..prob.nb).filter(|i| !skip_mask >> i & 1 != 0) {
            let free = prob.free.get(i).copied().unwrap_or(0) & (1 << j) != 0;
            if free && extra != (Some(i), Some(j)) {
                self.add_ways(g, prob, (i, j), own)?;
            }
        }
        Some(())
    }

    /// The arcs of blocker `i` to those of the nodes `own` of attacker `j` that are of its kind. With
    /// more than one they start at a node of the pair, so that it blocks `j` once.
    fn add_ways(
        &self,
        g: &mut Graph<'_>,
        prob: &BlockProblem,
        (i, j): (usize, usize),
        own: &[(u64, u16)],
    ) -> Option<()> {
        let of = |x: &&(u64, u16)| x.0 >> i & 1 != 0;
        let lure = -i16::from(prob.pair_lure(i, j));
        let from = (2 + i) as u16;
        let (from, lure) = if own.iter().filter(of).count() > 1 {
            let pair = g.add_node()?;
            g.add_edge(from, pair, 1, lure).then_some(())?;
            (pair, 0)
        } else {
            (from, lure)
        };
        let mut ways = own.iter().filter(of);
        ways.all(|&(_, node)| g.add_edge(from, node, 1, lure))
            .then_some(())
    }
}

impl BlockProblem {
    /// Says that attacker `a_idx` must be blocked by a creature of `kind` if able: a bit for each
    /// blocker.
    pub(in crate::control::combat) fn must_be_blocked_by(&mut self, a_idx: usize, kind: u64) {
        // With none of the kind there is nothing to obey.
        if kind != 0 {
            self.by_some.add(Asks {
                attacker: a_idx,
                kind,
                weight: 1,
            });
        }
    }

    /// The problem once `b_idx` blocks `a_idx`, as to what that obeys.
    #[cold]
    #[inline(never)]
    pub(super) fn obeyed_by(&self, b_idx: usize, a_idx: usize) -> Self {
        let mut out = self.clone();
        out.by_some = BySome::NONE;
        for r in self.by_some.all() {
            if r.attacker != a_idx || r.kind & (1 << b_idx) == 0 {
                out.by_some.add(*r);
            }
        }
        out
    }
}

/// Solves one menace branch of `prob`; `None` if a lower bound or capacity
/// cannot be satisfied. `chosen` names blockers that must block, and then holds those that do.
#[inline]
pub(super) fn solve_branch(
    prob: &BlockProblem,
    nodes: &mut [FlowNode],
    arcs: &mut [FlowArc],
    (skip_mask, chosen): (u64, Option<&mut u64>),
    extra: (Option<usize>, Option<usize>),
    active_menace: u64,
    allow_taxed_owed: bool,
) -> Option<i32> {
    if prob.by_some.n < 2 {
        return solve_apart(
            prob,
            nodes,
            arcs,
            (skip_mask, chosen),
            extra,
            active_menace,
            allow_taxed_owed,
        );
    }
    solve_joined(
        prob,
        nodes,
        arcs,
        (skip_mask, chosen),
        extra,
        active_menace,
        allow_taxed_owed,
    )
}

/// [`solve_branch`] with several requirements: the best of asking those that one creature could obey
/// apart and as one.
#[cold]
#[inline(never)]
fn solve_joined(
    prob: &BlockProblem,
    nodes: &mut [FlowNode],
    arcs: &mut [FlowArc],
    (skip_mask, mut chosen): (u64, Option<&mut u64>),
    extra: (Option<usize>, Option<usize>),
    active_menace: u64,
    allow_taxed_owed: bool,
) -> Option<i32> {
    let (pairs, n) = prob.by_some.pairs();
    let pairs = pairs.get(..n)?;
    let force = chosen.as_deref().copied().unwrap_or(0);
    let mut best: Option<i32> = None;
    let mut case = prob.clone();
    for mask in 0..1u32 << n {
        let Some(joined) = prob.by_some.joined(pairs, mask) else {
            continue;
        };
        case.by_some = joined;
        let mut set = force;
        let asked = (skip_mask, chosen.is_some().then_some(&mut set));
        let v = solve_apart(
            &case,
            nodes,
            arcs,
            asked,
            extra,
            active_menace,
            allow_taxed_owed,
        );
        if let Some(v) = v.filter(|v| best.is_none_or(|b| *v > b)) {
            best = Some(v);
            if let Some(c) = chosen.as_deref_mut() {
                *c = set;
            }
        }
    }
    best
}
