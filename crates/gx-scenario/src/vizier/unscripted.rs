//! `gx-scenario::vizier::unscripted`: payments a case leaves to the runner
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).
//!
//! The suite pays a payment that an action opens and the next one does not
//! answer: with a payment line, a cancel or a choice of its own.

use super::Driver;
use super::drive::PASSES;
use crate::dsl::{Arg, Verb};
use crate::run::engine::PaymentPending;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

impl Driver<'_> {
    /// After the action at `at`: pays each payment asked (CR 118.12) that the
    /// next action does not answer, and settles what waited for it.
    pub(super) fn pay_unscripted(&mut self, at: usize) -> Result<(), Refusal> {
        self.pay_sole_object(at)?;
        for _ in 0..PASSES {
            let PaymentPending::Ask(seat) = self.pay_state()? else {
                return Ok(());
            };
            if self.pay.is_some() || self.answered_next(at, usize::from(seat)) {
                return Ok(());
            }
            self.pay_ask(at, usize::from(seat))?;
        }
        Ok(())
    }

    /// After a yes that ends the case: the one object the cost can take is paid (CR 118.12).
    fn pay_sole_object(&mut self, at: usize) -> Result<(), Refusal> {
        let Some(Act::ChooseWord { by, word, .. }) = self.case.actions.get(at) else {
            return Ok(());
        };
        if !word.eq_ignore_ascii_case("true") || self.later(at).next().is_some() {
            return Ok(());
        }
        match self.pending_choice()? {
            Some(p) if p.topic == "permanent" && !p.done && p.choices.len() == 1 => {
                self.apply(*by, Verb::Choose, vec![Arg::Int(i64::from(p.choices[0]))])
            }
            _ => Ok(()),
        }
    }

    /// Whether the case answers the payment asked of `seat` next, perhaps
    /// after mana abilities of theirs (CR 605.3a).
    fn answered_next(&self, at: usize, seat: usize) -> bool {
        let mut next = self.later(at);
        match next.next() {
            Some(Act::Activate { by, .. }) if *by == seat => next
                .find(|a| !matches!(a, Act::Activate { by, .. } if *by == seat))
                .is_some_and(|a| matches!(a, Act::Payment { .. } | Act::Cancel(_))),
            Some(a) => may_answer(a),
            None => false,
        }
    }

    /// Before a choice of `by`'s that names an object or a player
    /// while a payment is asked of them: the choice answers what follows the
    /// payment, so that is made first (CR 118.12, 603.12). So is a cost
    /// whose object the choice names. A yes to paying life is the case's own.
    pub(super) fn pay_before_answer(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let (by, one) = match a {
            Act::Choose { by, value, .. } => (*by, Some(value)),
            Act::ChooseMany {
                by,
                picks: PickList::Targets(ts),
            } => match ts.as_slice() {
                [] => return Ok(()),
                [one] => (*by, Some(one)),
                _ => (*by, None),
            },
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
        if !self.asks_mana(by) && !self.yes_asks_more(by) {
            return Ok(());
        }
        self.pay_ask(at - 1, by)
    }

    /// Whether a yes to the payment asked of `by` goes on to its mana.
    #[cold]
    #[inline(never)]
    pub(super) fn asks_mana(&self, by: usize) -> bool {
        self.probe().is_some_and(|mut probe| {
            probe.pay_apart(by).is_ok()
                && probe
                    .apply(by, Verb::Choose, vec![Arg::Word("yes".into())])
                    .is_ok()
                && matches!(probe.pay_state(), Ok(PaymentPending::Window { .. }))
        })
    }

    /// Whether the amount `n` at the open question is paid with mana: the pool pays it, or the
    /// engine asks for its sources.
    #[cold]
    #[inline(never)]
    pub(super) fn costs_mana(&self, by: usize, n: i64) -> bool {
        self.probe().is_some_and(|mut probe| {
            let Ok(before) = probe.pool_of(by) else {
                return false;
            };
            probe.pay_apart(by).is_ok()
                && probe.apply(by, Verb::Choose, vec![Arg::Int(n)]).is_ok()
                && (matches!(probe.pay_state(), Ok(PaymentPending::Window { .. }))
                    || probe.pool_of(by).is_ok_and(|p| p != before))
        })
    }

    fn names_asker(&mut self, t: &Target) -> Result<bool, Refusal> {
        match self.target(t)? {
            Arg::Handle(h) => self.yes_no_accepts(&h),
            _ => Ok(false),
        }
    }

    fn pay_ask(&mut self, at: usize, seat: usize) -> Result<(), Refusal> {
        self.accept_ask(at, seat, (&[0; 6], &[0; 6]))?;
        // The objects the answer names pay the rest; a `payment` line after them has nothing left.
        self.amount_paid = true;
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
            | Act::ChooseDungeon { .. }
    )
}
