//! `gx-core::control::combat::solver::company`: the best completion of a block declaration while a
//! check says who may block together (CR 509.1b, 509.1c).
//!
//! The flow finds who blocks for the most requirements and knows nothing of company. So its answer is
//! checked as one set ([`Company::legal`]), and where a creature has too few or too many others the
//! question is split at that creature: it does not block, or it does and one of those that may join
//! it does too. The parts hold every legal declaration, and a part that can't beat the best answer
//! so far is left out. Only the creatures of the declaring player count (CR 802.4b).

use gx_state::store::d10_combat::{FlowArc, FlowNode};

use super::{BlockProblem, Graph, SRC, solve_branch};
use crate::control::combat::checks::company::{Company, NOBODY, count, with, without};
use crate::control::combat::{SlotSet, has_slot, set_slot};

/// Most flows of one question. With more, the best answer so far stands.
const FLOWS: u32 = 4096;

/// What the checks say of the seat's blockers, and those it has declared.
#[derive(Clone)]
pub(super) struct Together {
    co: Company,
    declared: SlotSet,
}

/// The blockers whose first unit of flow is used, a bit each.
pub(super) fn sources(g: &Graph<'_>) -> u64 {
    let mut out = 0u64;
    let used = g.arcs.iter().take(g.n_arcs).step_by(2);
    for a in used.filter(|a| a.flow > 0) {
        let from = g.arcs.get(usize::from(a.rev)).map(|r| r.to);
        if from == Some(SRC) {
            out |= 1u64 << (a.to - 2);
        }
    }
    out
}

/// One question: who may not block any more, the block that is added, and the set that is sure.
struct Ask<'a> {
    of: &'a Company,
    extra: (Option<usize>, Option<usize>),
    sure: SlotSet,
    best: Option<i32>,
    left: u32,
}

impl BlockProblem {
    /// Says who may block together: `co` of the creatures that may still block and of `declared`.
    pub(in crate::control::combat) fn set_company(&mut self, co: Company, declared: SlotSet) {
        self.together = Some(Together { co, declared });
    }

    /// Whether some check says who may block together.
    pub(in crate::control::combat) const fn has_company(&self) -> bool {
        self.together.is_some()
    }

    /// Whether the creatures declared so far may block with no others (CR 509.1b).
    pub(in crate::control::combat) fn stands(&self) -> bool {
        { self.together.as_ref() }.is_none_or(|t| t.co.legal(&t.declared))
    }

    /// The slots of the blockers `of`.
    fn slots(&self, of: u64) -> SlotSet {
        let mut out = NOBODY;
        for (i, &s) in self.b_slot.iter().take(self.nb).enumerate() {
            if of & (1 << i) != 0 {
                set_slot(&mut out, s);
            }
        }
        out
    }

    /// The most requirements that a legal completion obeys: without the blockers `skip`, and with the
    /// block of attacker `extra_a` by blocker `me` made already; `None` if there is none.
    #[cold]
    #[inline(never)]
    pub(super) fn together(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        t: &Together,
        (skip, extra_b, extra_a, me): (u64, Option<usize>, Option<usize>, Option<usize>),
    ) -> Option<i32> {
        let me = me.map_or(NOBODY, |i| self.slots(1 << i));
        let mut ask = Ask {
            of: &t.co,
            extra: (extra_b, extra_a),
            sure: with(&t.declared, &me),
            best: None,
            left: FLOWS,
        };
        self.part(nodes, arcs, &mut ask, (skip, 0));
        ask.best
    }

    /// Answers `ask` for the completions in which the blockers `force` block and `skip` do not.
    fn part(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        ask: &mut Ask<'_>,
        (skip, force): (u64, u64),
    ) {
        if skip & force != 0 {
            return;
        }
        let (branch, n) = self.menace_branches(skip, force, ask.extra.1);
        // A set that would be better than the best, but is not legal.
        let mut wrong: Option<(i32, u64)> = None;
        for mask in 0..1u32 << n {
            let mut on = 0u64;
            for (k, &j) in branch.iter().take(n).enumerate() {
                on |= u64::from(mask >> k & 1) << j;
            }
            if ask.left == 0 {
                return;
            }
            ask.left -= 1;
            let mut set = force;
            let v = solve_branch(
                self,
                nodes,
                arcs,
                (skip, Some(&mut set)),
                ask.extra,
                on,
                false,
            );
            let Some(v) = v.filter(|v| ask.best.is_none_or(|b| *v > b)) else {
                continue;
            };
            if ask.of.legal(&with(&ask.sure, &self.slots(set))) {
                ask.best = Some(v);
            } else if wrong.is_none_or(|w| v > w.0) {
                wrong = Some((v, set));
            }
        }
        if let Some((v, set)) = wrong
            && ask.best.is_none_or(|b| v > b)
        {
            self.split(nodes, arcs, ask, (skip, force, set));
        }
    }

    /// Splits the question at a creature of `set` that has too few others in it, or too many.
    fn split(
        &self,
        nodes: &mut [FlowNode],
        arcs: &mut [FlowArc],
        ask: &mut Ask<'_>,
        (skip, force, set): (u64, u64, u64),
    ) {
        let set = with(&ask.sure, &self.slots(set));
        let all = (1u64 << self.nb) - 1;
        let sure = with(&ask.sure, &self.slots(force));
        // Those in `of` who are not settled yet, a bit each.
        let open = |of: &dyn Fn(u16) -> bool| {
            let mut out = 0u64;
            for (i, &s) in self.b_slot.iter().take(self.nb).enumerate() {
                if skip & (1 << i) == 0 && !has_slot(&sure, s) && of(s) {
                    out |= 1 << i;
                }
            }
            out
        };
        let (who, join, alone) = if let Some(x) = ask.of.unmet(&set) {
            // It needs at least one more of those who may still join.
            (
                x.slot,
                open(&|s| s != x.slot && has_slot(&x.with, s)),
                false,
            )
        } else if let Some((s, most)) = ask.of.crowded(&set) {
            let who = s as u16;
            let mut me = NOBODY;
            set_slot(&mut me, who);
            let others = count(&without(&sure, &me));
            if others > most {
                (who, 0, false)
            } else if others == most {
                (who, 0, true)
            } else {
                (who, open(&|s| s != who), true)
            }
        } else {
            return;
        };
        let me = open(&|s| s == who);
        if me != 0 {
            self.part(nodes, arcs, ask, (skip | me, force));
        }
        let force = force | me;
        // Those of the set who are sure to block, but may block one more, stay in the flow.
        let mut settled = force;
        for (i, &s) in self.b_slot.iter().take(self.nb).enumerate() {
            settled |= u64::from(has_slot(&ask.sure, s)) << i;
        }
        if alone {
            self.part(nodes, arcs, ask, (skip | (all & !settled), force));
        }
        let mut gone = 0u64;
        for i in (0..self.nb).filter(|i| join & (1 << i) != 0) {
            let bit = 1u64 << i;
            let out = if alone { all & !settled & !bit } else { gone };
            self.part(nodes, arcs, ask, (skip | out, force | bit));
            gone |= bit;
        }
    }
}
