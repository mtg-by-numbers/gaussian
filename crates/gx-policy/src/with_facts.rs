//! [`WithFacts`]: any policy, answering with the printed card facts attached
//! to every decision (SRCH-WALK1).
//!
//! A policy that reads printed card facts ([`gx_encode::SeatView::facts_of`],
//! HB1b) sees them only when the [`Pending`] carries a table. A driver that
//! calls [`crate::answer_with_names`] attaches none; a search that walks with
//! such a policy inside its own simulations has no driver to attach them. The
//! wrapper does it on the policy's side of the call.
//!
//! The facts fence is unchanged: `facts_of` answers `None` for an object the
//! seat does not know, so a table of the whole program leaks nothing about a
//! hidden card.

use gx_core::control::DecisionKind;
use gx_encode::facts::CardFacts;
use gx_encode::{Pending, SeatView};

use crate::{Ctx, Info, Policy, obs};

/// `inner`, with `facts` attached to the [`Pending`] of every `choose`.
///
/// Everything else (`info`, `reset`, `note`, `forced`) forwards. Allocates nothing and
/// reads no clock.
#[derive(Clone, Copy, Debug)]
pub struct WithFacts<'f, P> {
    inner: P,
    facts: &'f CardFacts,
}

impl<'f, P> WithFacts<'f, P> {
    /// Wraps `inner`, attaching `facts` to each decision it answers.
    pub const fn new(inner: P, facts: &'f CardFacts) -> Self {
        WithFacts { inner, facts }
    }

    /// The wrapped policy.
    pub fn into_inner(self) -> P {
        self.inner
    }
}

impl<P: Policy + Clone> Policy for WithFacts<'_, P> {
    fn info(&self) -> &'static Info {
        self.inner.info()
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.inner.reset(seed, seat);
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        self.inner.choose(v, &p.with_facts(self.facts), cx)
    }

    fn note(&self) -> obs::Note {
        self.inner.note()
    }

    fn forced(&mut self, kind: DecisionKind) -> bool {
        self.inner.forced(kind)
    }

    fn track_repeat(&mut self, on: bool) {
        self.inner.track_repeat(on);
    }

    fn fork_from(&mut self, src: &Self)
    where
        Self: Sized + Clone,
    {
        self.inner.fork_from(&src.inner);
    }
}
