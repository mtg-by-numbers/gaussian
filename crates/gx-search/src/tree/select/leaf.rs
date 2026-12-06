//! The leaf a simulation scores: where the world stands, read after the stack
//! (or the turn) is settled when `Config::leaf_settle` asks for it. Kept in a
//! child module of `select` so that file stays under the 750-line cap.

use crate::sim::leaf::{self, Leaf};
use crate::sim::walk::{self, At};
use crate::sim::{SEATS, Settle};

use super::Outcome;
use super::Sim;
use super::{Policy, Searcher};

/// The leaf helpers, beside the searcher's private buffers.
impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// The leaf where the world stands. When the simulation reached a searched
    /// point and `cfg.leaf_settle` asks for it, the base policy answers on
    /// through the stack (or the turn) first: the node's `(seat, kind)` was
    /// decided before the settle, so only the value moves. A settle that
    /// stalls is scored where it stalled (`Outcome::settle_stalled`).
    pub(super) fn leaf_at(&mut self, at: At, sim: &mut Sim, out: &mut Outcome) -> [i64; SEATS] {
        let mut stood = at;
        if let At::Searched(dec) = at
            && sim.cfg.leaf_settle != Settle::None
        {
            let cap = sim.cfg.walk_cap.saturating_sub(sim.spent);
            let r = walk::settle(
                &mut self.world,
                &mut self.pols,
                self.program,
                sim.seed,
                dec,
                sim.cfg.leaf_settle,
                cap,
            );
            sim.spent += r.tallies.decisions;
            out.decisions += u64::from(r.tallies.decisions);
            out.turns += u64::from(r.tallies.turns);
            out.settled += u64::from(r.tallies.decisions);
            match r.at {
                At::Capped => out.capped += 1,
                At::Stalled => out.settle_stalled += 1,
                _ => {}
            }
            stood = r.at;
        }
        if !walk::stack_empty(&self.world) {
            out.leaf_stack += 1;
        }
        if self.oracle.is_some()
            && let Some(v) = self.oracle_value(stood, sim)
        {
            return v;
        }
        self.leaf(sim.cfg.leaf)
    }

    /// The leaf where the world stands.
    pub(super) fn leaf(&mut self, kind: Leaf) -> [i64; SEATS] {
        leaf::value_with(
            &self.world.g,
            &mut self.world.d,
            self.program,
            &mut self.world.x,
            kind,
        )
    }
}
