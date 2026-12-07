//! The net prior at a node the tree creates (N2, `[seat.eval] prior =
//! "net"`): read where the world that creates the node stands, over that
//! world's candidates, before the leaf is settled; and, when the searching
//! seat decides there and the leaf is read where it stands, from the same
//! net `eval` as the leaf's value. Kept in a child module of `select` so
//! that file stays under the line cap.
//!
//! Design: [`crate::tree::node`] ("A net prior"), [`crate::eval::net`].

use gx_core::control::Decision;

use crate::eval::Ask;
use crate::sim::walk::{self, At};
use crate::sim::{Leaf, MAX_CANDIDATES, SEATS, Settle};
use crate::tree::key::Cands;
use crate::tree::node::Priors;

use super::Outcome;
use super::Sim;
use super::{Policy, Searcher};

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// The net prior over `cands` at `dec` (legal list `codes`) where the
    /// world stands, when the evaluator reads one; a refusal is counted and
    /// the node keeps the uniform prior.
    pub(super) fn prior_here(
        &mut self,
        dec: &Decision,
        codes: &[u32],
        cands: &Cands,
        out: &mut Outcome,
    ) -> Option<Priors> {
        if !self.eval.prior_on() {
            return None;
        }
        let (mut p, code) = priors_of(cands);
        let n = usize::from(p.n);
        let w = &mut self.world;
        let ask = Ask {
            dec,
            codes,
            cands: &code[..n],
            out: &mut p.p[..n],
        };
        let r = self
            .eval
            .prior(&mut w.g, &mut w.d, self.program, &mut w.x, ask);
        self.kept(r.is_ok(), p, out)
    }

    /// The leaf where the world stands at `at` (as `leaf_at` reads it) and,
    /// at a searched point with a net prior, the prior there, read before
    /// the leaf moves the world. One net `eval` answers both when the
    /// searching seat decides at `at`, the leaf is `mix` reading a net slot,
    /// no oracle scores it, and the settle would not move the world (none, or
    /// `stack` with the stack empty): the leaf is then the bits `leaf_at`
    /// gives.
    pub(super) fn leaf_prior(
        &mut self,
        at: At,
        (codes, cands): (&[u32], &Cands),
        sim: &mut Sim,
        out: &mut Outcome,
    ) -> ([i64; SEATS], Option<Priors>) {
        let At::Searched(dec) = at else {
            return (self.leaf_at(at, sim, out), None);
        };
        if !self.eval.prior_on() {
            return (self.leaf_at(at, sim, out), None);
        }
        let still = match sim.cfg.leaf_settle {
            Settle::None => true,
            Settle::Stack => walk::stack_empty(&self.world),
            Settle::Turn | Settle::Turns(_) => false,
        };
        let shared = still
            && sim.cfg.leaf == Leaf::Mix
            && self.eval.reads_net()
            && self.oracle.is_none()
            && dec.answerer == sim.searching;
        if !shared {
            let p = self.prior_here(&dec, codes, cands, out);
            return (self.leaf_at(at, sim, out), p);
        }
        if !walk::stack_empty(&self.world) {
            out.leaf_stack += 1;
        }
        let (mut p, code) = priors_of(cands);
        let n = usize::from(p.n);
        let w = &mut self.world;
        let ask = Ask {
            dec: &dec,
            codes,
            cands: &code[..n],
            out: &mut p.p[..n],
        };
        let (v, r) = self.eval.value_prior(
            &mut w.g,
            &mut w.d,
            self.program,
            &mut w.x,
            sim.searching,
            ask,
        );
        out.prior_shared += 1;
        (v, self.kept(r.is_ok(), p, out))
    }

    /// Seeds node `c`'s pending priors, when it has them.
    pub(super) fn seed(&mut self, c: u32, p: Option<&Priors>, out: &mut Outcome) {
        if let Some(p) = p {
            self.tree.seed(c, p);
            out.priors += 1;
        }
    }

    /// `p` when the prior was read, else counts the refusal.
    fn kept(&self, ok: bool, p: Priors, out: &mut Outcome) -> Option<Priors> {
        if ok {
            return Some(p);
        }
        out.prior_refused += 1;
        None
    }
}

/// The keys of `cands` in a [`Priors`] with no prior yet, and each one's
/// code index.
fn priors_of(cands: &Cands) -> (Priors, [u16; MAX_CANDIDATES]) {
    let mut p = Priors {
        n: cands.n,
        ..Priors::default()
    };
    let mut code = [0u16; MAX_CANDIDATES];
    for ((k, c), x) in p.key.iter_mut().zip(&mut code).zip(cands.as_slice()) {
        (*k, *c) = (x.key, x.code);
    }
    (p, code)
}
