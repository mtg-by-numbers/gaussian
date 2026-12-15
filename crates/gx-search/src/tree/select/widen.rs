//! Progressive widening: how many of a node's candidates one visit offers,
//! and in what order they are admitted. Kept in a child module of `select`
//! so that file stays under the 750-line cap.

use super::Outcome;
use super::Sim;
use super::{Policy, Searcher};

use gx_core::control::DecisionKind;

use crate::sim::{MAX_CANDIDATES, width};
use crate::tree::key::{Cands, EdgeKey};

/// Orders `keys[..n]` by descending `prior(key)`, preserving candidate order
/// on ties (so equal or all-zero priors leave `keys[..n]` unchanged).
pub(crate) fn rank_keys(
    keys: &mut [EdgeKey; MAX_CANDIDATES],
    n: usize,
    prior: impl Fn(EdgeKey) -> u32,
) {
    let mut ps = [0u32; MAX_CANDIDATES];
    for i in 0..n {
        ps[i] = prior(keys[i]);
    }
    for i in 1..n {
        let k = keys[i];
        let p = ps[i];
        let mut j = i;
        while j > 0 && ps[j - 1] < p {
            keys[j] = keys[j - 1];
            ps[j] = ps[j - 1];
            j -= 1;
        }
        keys[j] = k;
        ps[j] = p;
    }
}

/// The widening helpers, beside the searcher's private slabs.
impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// The node's candidates this visit offers, and how many keys the widening
    /// withheld: a node offers its first `width` candidates only, the tail
    /// admitted as its visits grow. With a net prior active (`prior = "net"`),
    /// withheld visits rank candidates in descending net-prior order (ties
    /// broken deterministically by candidate order) so the highest-prior
    /// actions are revealed first. A withheld key is a cut, as one the node
    /// had no room for is.
    pub(super) fn offered(
        &self,
        node: u32,
        cands: &Cands,
        sim: &Sim,
        out: &mut Outcome,
    ) -> ([EdgeKey; MAX_CANDIDATES], usize) {
        let n_cand = usize::from(cands.n);
        let cap = sim.cap_for(self.tree.node(node).seat);
        let w = width(
            self.tree.node(node).visits,
            sim.cfg.prior_top_k,
            sim.cfg.widen_visits,
            cap,
        );
        let mut keys = [EdgeKey(0); MAX_CANDIDATES];
        for (dst, k) in keys.iter_mut().zip(cands.keys()) {
            *dst = k;
        }
        // A quiet priority point (`Config::prior_quiet`): the pass is offered
        // first and alone, the rest as `prior_top_k = 1` admits them.
        let quiet = self.quiet(node, &keys[..n_cand], sim.cfg.prior_quiet);
        let w = if quiet {
            let w1 = width(self.tree.node(node).visits, 1, sim.cfg.widen_visits, cap);
            if w1 < w {
                out.quiet += 1;
            }
            w.min(w1)
        } else {
            w
        };
        let pass = if w >= cap { n_cand } else { w.min(n_cand) };
        out.cut += (n_cand.min(cap) - pass) as u32;
        if pass < n_cand && self.tree.has_priors() {
            rank_keys(&mut keys, n_cand, |k| {
                if quiet && k.is_priority_pass() {
                    u32::MAX
                } else {
                    self.tree.prior_for(node, k)
                }
            });
        }
        (keys, pass)
    }

    /// Whether `keys` is a quiet priority point: a net prior is on, the list
    /// holds one pass and another move, each with a seeded prior (a read of
    /// `0` is none), and the largest prior of the others is under `quiet`.
    /// `quiet == 0` is off.
    fn quiet(&self, node: u32, keys: &[EdgeKey], quiet: u32) -> bool {
        if quiet == 0 || keys.len() < 2 || !self.tree.has_priors() {
            return false;
        }
        let (mut pass, mut top) = (false, 0u32);
        for &k in keys {
            let p = self.tree.prior_for(node, k);
            if p == 0 || (k.is_priority_pass() && pass) {
                return false;
            }
            if k.is_priority_pass() {
                pass = true;
            } else if k.kind() != DecisionKind::Priority as u8 {
                return false;
            } else {
                top = top.max(p);
            }
        }
        pass && top < quiet
    }
}

#[cfg(test)]
mod tests {
    use super::rank_keys;
    use crate::sim::MAX_CANDIDATES;
    use crate::tree::key::EdgeKey;
    use crate::tree::node::{NONE, Priors, Tree};
    use gx_core::control::DecisionKind;
    use gx_core::legal::class;

    #[test]
    fn only_a_priority_pass_is_a_pass_key() {
        let k = |kind: DecisionKind, c: u8| EdgeKey::pack(kind as u8, 0, c, 0, 0, 0);
        assert!(k(DecisionKind::Priority, class::PASS).is_priority_pass());
        assert!(!k(DecisionKind::Priority, class::MANA).is_priority_pass());
        assert!(!k(DecisionKind::Choose, class::PASS).is_priority_pass());
    }

    #[test]
    fn rank_keys_orders_by_descending_prior_and_preserves_ties() {
        let mut tree = Tree::new();
        tree.set_priors(true);
        tree.reserve(4);
        let r0 = tree.add(0, 0, NONE, NONE).expect("root");
        let orig = [
            EdgeKey(10),
            EdgeKey(20),
            EdgeKey(30),
            EdgeKey(40),
            EdgeKey(50),
            EdgeKey(0),
        ];
        let mut p = Priors {
            n: 5,
            ..Priors::default()
        };
        p.key[..5].copy_from_slice(&orig[..5]);
        // Ties between EdgeKey(20) and EdgeKey(40) at 20_000, and EdgeKey(10)
        // is lower than EdgeKey(30).
        p.p[..5].copy_from_slice(&[5_000, 20_000, 30_000, 20_000, 536]);
        tree.seed(r0, &p);

        let mut keys = orig;
        rank_keys(&mut keys, 5, |k| tree.prior_for(r0, k));
        assert_eq!(
            &keys[..5],
            &[
                EdgeKey(30),
                EdgeKey(20),
                EdgeKey(40),
                EdgeKey(10),
                EdgeKey(50),
            ]
        );

        // After revealing the top 2 via visit, prior_for still finds both
        // active edges and pending slots identically.
        let mut avail = [0u32; MAX_CANDIDATES];
        let (a, cut) = tree.visit(r0, keys[..2].iter().copied(), 6, &mut avail);
        assert_eq!((a, cut), (2, 0));
        let mut keys_after = orig;
        rank_keys(&mut keys_after, 5, |k| tree.prior_for(r0, k));
        assert_eq!(&keys_after[..5], &keys[..5]);

        // With priors off, prior_for returns 0 and candidate order is preserved.
        tree.set_priors(false);
        let mut uniform = orig;
        rank_keys(&mut uniform, 5, |k| tree.prior_for(r0, k));
        assert_eq!(&uniform[..5], &orig[..5]);
    }
}
