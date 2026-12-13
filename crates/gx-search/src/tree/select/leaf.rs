//! The leaf a simulation scores: where the world stands, read after the stack
//! (or the turn) is settled when `Config::leaf_settle` asks for it. Kept in a
//! child module of `select` so that file stays under the 750-line cap.

use crate::determinise::St;
use crate::eval::Evaluator;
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
            let cap = sim.cfg.settle_budget(sim.spent);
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
        self.leaf(sim)
    }

    /// The leaf where the world stands: `sim.cfg.leaf`, and under
    /// [`Leaf::Mix`] the searcher's evaluator as the searching seat sees the
    /// world. When `sim.cfg.urgency > 0`, applies the non-muting winning-line
    /// urgency bonus on terminal wins and opponent eliminations.
    pub(super) fn leaf(&mut self, sim: &Sim) -> [i64; SEATS] {
        let w = &mut self.world;
        let mut v = match sim.cfg.leaf {
            Leaf::Mix => self
                .eval
                .value(&mut w.g, &mut w.d, self.program, &mut w.x, sim.searching),
            kind => leaf::value_with(&w.g, &mut w.d, self.program, &mut w.x, kind),
        };
        if sim.cfg.urgency > 0 {
            apply_urgency(&w.g, sim, &mut v);
        }
        v
    }

    /// The evaluator `Leaf::Mix` scores with ([`Evaluator::default`], the
    /// played leaf, until set).
    pub fn with_eval(mut self, eval: Evaluator) -> Self {
        self.eval = eval.ready();
        self
    }

    /// How many net `eval`s the evaluator has run (a count for tests and
    /// cost reports).
    pub fn evals(&self) -> u64 {
        self.eval.evals()
    }
}

/// Non-muting winning-line urgency bonus in Q16 of [`leaf::POT`].
///
/// Normal mid-game leaves with no elimination are left untouched (preserving
/// full `[0, 1]` simplex contrast for `net:value` inside `leaf=mix`). Terminal
/// wins get `+urgency / (1 + dt)` for each winning seat; non-terminal leaves
/// where at least one opponent was eliminated since the root get a proportional
/// urgency boost `(urgency * eliminated * v[s]) / (2 * POT * (1 + dt))`.
fn apply_urgency(g: &St, sim: &Sim, v: &mut [i64; SEATS]) {
    let urgency = i64::from(sim.cfg.urgency);
    let dt = i64::from(g.turn_plan.turn_no.saturating_sub(sim.root_turn));
    let decay = 1 + dt;
    if leaf::over(g) {
        let bonus = urgency / decay;
        for val in v.iter_mut() {
            if *val > 0 {
                *val = val.saturating_add(bonus);
            }
        }
        return;
    }
    let live_mask = leaf::live(g);
    let leaf_live = live_mask.count_ones() as u8;
    let eliminated = i64::from(sim.root_live.saturating_sub(leaf_live));
    if eliminated == 0 {
        return;
    }
    let denom = 2 * leaf::POT * decay;
    for (s, val) in v.iter_mut().enumerate() {
        if live_mask & (1 << s) != 0 && *val > 0 {
            let bonus = (urgency * eliminated * *val) / denom;
            *val = val.saturating_add(bonus);
        }
    }
}
