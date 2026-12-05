//! Progressive widening: how many of a node's candidates one visit offers.
//! Kept in a child module of `select` so that file stays under the 750-line
//! cap.

use super::Outcome;
use super::Sim;
use super::{Policy, Searcher};

use crate::sim::width;

/// The widening helpers, beside the searcher's private slabs.
impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// The node's candidates this visit offers, and how many keys the widening
    /// withheld: a node offers its first `width` candidates only, the tail
    /// admitted as its visits grow. A withheld key is a cut, as one the node
    /// had no room for is.
    pub(super) fn offered(&self, node: u32, n_cand: usize, sim: &Sim, out: &mut Outcome) -> usize {
        let cap = sim.cap_for(self.tree.node(node).seat);
        let w = width(
            self.tree.node(node).visits,
            sim.cfg.prior_top_k,
            sim.cfg.widen_visits,
            cap,
        );
        let pass = if w >= cap { n_cand } else { w.min(n_cand) };
        out.cut += (n_cand.min(cap) - pass) as u32;
        pass
    }
}
