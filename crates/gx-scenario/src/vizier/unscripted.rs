//! `gx-scenario::vizier::unscripted`: payments a case leaves to the runner
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).
//!
//! The suite pays a payment that an action opens and the next one does not
//! answer: with a payment line, a cancel or a choice of its own.

use super::Driver;
use super::drive::PASSES;
use crate::run::engine::PaymentPending;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

impl Driver<'_> {
    /// After the action at `at`: pays each payment asked (CR 118.12) that the
    /// next action does not answer, and settles what waited for it.
    pub(super) fn pay_unscripted(&mut self, at: usize) -> Result<(), Refusal> {
        for _ in 0..PASSES {
            let PaymentPending::Ask(seat) = self.pay_state()? else {
                return Ok(());
            };
            if self.pay.is_some() || self.later(at).next().is_some_and(may_answer) {
                return Ok(());
            }
            self.pay_ask(at, usize::from(seat))?;
        }
        Ok(())
    }

    /// Before a choice of `by`'s that names an object, a player or a number
    /// while a payment is asked of them: the choice answers what follows the
    /// payment, so that is made first (CR 118.12, 603.12).
    pub(super) fn pay_before_answer(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let (by, one) = match a {
            Act::Choose { by, value } => (*by, Some(value)),
            Act::ChooseMany {
                by,
                picks: PickList::Targets(ts),
            } => match ts.as_slice() {
                [] => return Ok(()),
                [one] => (*by, Some(one)),
                _ => (*by, None),
            },
            Act::ChooseNumber { by, .. } => (*by, None),
            _ => return Ok(()),
        };
        if at == 0 || !self.pay_ask_for(by)? {
            return Ok(());
        }
        // Naming the source of the question is the yes itself.
        if let Some(t) = one
            && (self.names_own_ability(t) || self.names_asker(t)?)
        {
            return Ok(());
        }
        self.pay_ask(at - 1, by)
    }

    fn names_asker(&mut self, t: &Target) -> Result<bool, Refusal> {
        match self.target(t)? {
            crate::dsl::Arg::Handle(h) => self.yes_no_accepts(&h),
            _ => Ok(false),
        }
    }

    fn pay_ask(&mut self, at: usize, seat: usize) -> Result<(), Refusal> {
        self.accept_ask(at, seat, (&[0; 6], &[0; 6]))?;
        if self.at_priority()? {
            let b = self.resume_to.take().unwrap_or(0);
            self.settle_on(at, b)?;
        }
        Ok(())
    }
}

/// Whether `a` may answer an open payment question.
fn may_answer(a: &Act) -> bool {
    matches!(
        a,
        Act::Payment { .. }
            | Act::Cancel(_)
            | Act::Concede(_)
            | Act::Choose { .. }
            | Act::ChooseMany { .. }
            | Act::ChooseOrdered { .. }
            | Act::ChooseNumber { .. }
            | Act::ChooseWord { .. }
            | Act::ChooseWords { .. }
            | Act::ChooseDivision { .. }
    )
}
