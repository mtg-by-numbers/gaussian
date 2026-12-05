//! `gx-search::tree::follow`: a driver plays the payment plan the tree chose.
//!
//! A plan edge's candidate carries the cast's own code, so [`Outcome::choice`]
//! alone plays the plain cast and automatic payment pays it with the engine's
//! own plan. A driver that wants the chosen plan holds a [`Follow`]: it answers
//! each source's mana ability while the seat holds priority (CR 605.3a: the
//! ability keeps priority, so the point is the same) and then the cast, whose
//! mana step pays the locked total from the pool (CR 601.2g-h). Mana left in
//! the pool empties when the step ends (CR 500.4).
//!
//! The steps are [`pay::plan_step`], the macro loop's own: the next source
//! still untapped, then the cast. The plan is held only while the decision's
//! `(kind, answerer, frame)` is the start's (the tree's macro loop checks the
//! same triple); any other decision, or a step this decision does not list,
//! drops it. Nothing here allocates or reads a clock.

use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::operand::{Action, decode};
use gx_core::mana::{self, Supply};

use crate::determinise::St;

use super::Outcome;
use super::pay::{self, Plan};

/// What the pool held when the plan's cast was reached (the live counterpart
/// of [`pay::count_pool`]), or that the plan was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    /// The pool covers the plan's total with nothing to spare.
    Exact,
    /// The pool does not cover it: automatic payment pays the rest.
    Short,
    /// The pool covers it with mana to spare, which floats (CR 500.4).
    Float,
    /// The plan was let go before its cast: another decision, or an unlisted
    /// step.
    Dropped,
}

/// The decision point a plan is played at.
type At = (DecisionKind, u8, u16);

/// A payment plan being played, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Follow {
    held: Option<(Plan, At)>,
}

impl Follow {
    /// Holds nothing.
    pub const NONE: Follow = Follow { held: None };

    /// Holds `o.plan` when `dec` is a priority decision and the plan is set.
    pub fn start(o: &Outcome, dec: &Decision) -> Follow {
        match o.plan {
            Some(p) if dec.kind == DecisionKind::Priority => Follow {
                held: Some((p, (dec.kind, dec.answerer, dec.frame))),
            },
            _ => Follow::NONE,
        }
    }

    /// Whether a plan is held.
    pub fn holds(&self) -> bool {
        self.held.is_some()
    }

    /// The plan's next code index at `dec` (listing `codes`): the next
    /// untapped source's mana ability, then the cast. On the cast step the
    /// pool is read against the plan's total (`Exact`, `Short` or `Float`) and
    /// the plan is let go. `(None, Some(Dropped))`, with nothing held after,
    /// at any other decision or when a step is not listed; `(None, None)`
    /// when nothing was held.
    pub fn next(
        &mut self,
        g: &mut St,
        dec: &Decision,
        codes: &[u32],
    ) -> (Option<u16>, Option<Live>) {
        let Some((plan, at)) = self.held else {
            return (None, None);
        };
        if (dec.kind, dec.answerer, dec.frame) != at {
            self.held = None;
            return (None, Some(Live::Dropped));
        }
        let Some(i) = pay::plan_step(g, codes, &plan) else {
            self.held = None;
            return (None, Some(Live::Dropped));
        };
        if !matches!(decode(codes[usize::from(i)]), Action::Cast { .. }) {
            return (Some(i), None);
        }
        self.held = None;
        let supply = Supply::of(mana::pool(g, dec.answerer));
        let live = if !mana::pays(&supply, &plan.pips, 0) {
            Live::Short
        } else if supply.units() > plan.pips.iter().map(|&x| u32::from(x)).sum() {
            Live::Float
        } else {
            Live::Exact
        };
        (Some(i), Some(live))
    }
}
