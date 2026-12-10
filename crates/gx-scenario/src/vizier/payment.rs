//! `gx-scenario::vizier::payment`: payment driving over `gx-core`
//! (`kind::PAY`, `Topic::Mana`, floating-pool validation; CR 118.12, 601.2h).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::PaymentPending;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, COLOURS, Payment};

type Pool = [u32; 6];
pub(super) type Prep = (usize, Pool, Option<usize>);

/// Bookkeeping for an in-progress payment sequence.
#[derive(Default)]
pub(super) struct PayTracker {
    seat: usize,
    before: Pool,
    explicit: Pool,
    paid: Option<Pool>,
    res_to: Option<usize>,
}

fn diff(a: &Pool, b: &Pool) -> Pool {
    core::array::from_fn(|i| a[i].saturating_sub(b[i]))
}

fn check_spent(actual: &Pool, explicit: &Pool) -> Result<(), Refusal> {
    let sum = |p: &Pool| -> u32 { p.iter().sum() };
    if sum(actual) > sum(explicit) {
        return Err(Refusal::illegal("unchosen floating mana cannot pay"));
    }
    if sum(explicit) > sum(actual) {
        return Err(Refusal::illegal("excess chosen mana for payment"));
    }
    if actual != explicit {
        return Err(Refusal::unsupported(
            "action:payment-spend-choice",
            "colour choice",
        ));
    }
    Ok(())
}

impl Driver<'_> {
    fn pay_state(&mut self) -> Result<PaymentPending, Refusal> {
        match self.eng.payment_state() {
            Some(Ok(s)) => Ok(s),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => Err(Refusal::fault(m)),
            None => Err(Refusal::fault("no game")),
        }
    }

    fn pool_of(&mut self, seat: usize) -> Result<Pool, Refusal> {
        self.eng
            .pool_by_colour(seat as u8)
            .ok_or_else(|| Refusal::fault("no game"))
    }

    pub(super) fn pay_done(&mut self, by: usize, abandon: bool) -> Result<(), Refusal> {
        match self.eng.pay_window_done(by as u8, abandon) {
            Some(Ok(())) => Ok(()),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => Err(Refusal::illegal(m)),
            None => Err(Refusal::fault("no game")),
        }
    }

    pub(super) fn begin_pay(
        &mut self,
        at: usize,
        by: usize,
        res: Option<usize>,
    ) -> Result<Option<Prep>, Refusal> {
        let next = self
            .case
            .actions
            .get(at + 1..)
            .unwrap_or(&[])
            .iter()
            .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        let empty_only = match next {
            Some(Act::Payment {
                by: p,
                kind: Payment::Spend(_),
            }) if *p == by => false,
            Some(Act::Payment {
                by: p,
                kind: Payment::Auto,
            }) if *p == by => true,
            _ => return Ok(None),
        };
        let before = self.pool_of(by)?;
        if empty_only && before != [0; 6] {
            return Ok(None);
        }
        Ok(Some((by, before, res)))
    }

    pub(super) fn finish_or_resolve(
        &mut self,
        prep: Option<Prep>,
        hold: bool,
    ) -> Result<(), Refusal> {
        let Some((by, before, res_to)) = prep else {
            return if hold { Ok(()) } else { self.resolve(0) };
        };
        if matches!(self.pay_state()?, PaymentPending::Ask(_)) {
            return Ok(());
        }
        let paid = match self.pay_state()? {
            PaymentPending::Window { seat, .. } if usize::from(seat) == by => None,
            _ => Some(diff(&before, &self.pool_of(by)?)),
        };
        self.pay = Some(PayTracker {
            seat: by,
            before,
            paid,
            res_to,
            ..PayTracker::default()
        });
        Ok(())
    }

    pub(super) fn payment(&mut self, by: usize, kind: &Payment) -> Result<(), Refusal> {
        match kind {
            Payment::Spend(colour) => self.pay_spend(by, colour),
            Payment::Commit | Payment::Auto | Payment::Cancel => self.pay_finish(by, kind),
        }
    }

    fn pay_spend(&mut self, by: usize, colour: &str) -> Result<(), Refusal> {
        let c = COLOURS
            .iter()
            .position(|&k| k == colour)
            .ok_or_else(|| Refusal::invalid(colour))?;
        if self.pay.is_none() {
            if !matches!(
                self.pay_state()?,
                PaymentPending::Ask(s) | PaymentPending::Window { seat: s, .. }
                    if usize::from(s) == by
            ) {
                return Err(Refusal::illegal("no payment is pending"));
            }
            self.pay = Some(PayTracker {
                seat: by,
                before: self.pool_of(by)?,
                ..PayTracker::default()
            });
        }
        let Some(t) = self.pay.as_mut().filter(|t| t.seat == by) else {
            return Err(Refusal::illegal("wrong player for payment spend"));
        };
        t.explicit[c] += 1;
        if t.explicit[c] > t.before[c] {
            return Err(Refusal::illegal("insufficient floating mana to spend"));
        }
        self.auto_declined = false;
        Ok(())
    }

    fn pay_finish(&mut self, by: usize, kind: &Payment) -> Result<(), Refusal> {
        let tr = self.pay.take();
        if tr.as_ref().is_some_and(|t| t.seat != by) {
            return Err(Refusal::illegal("wrong player for payment"));
        }
        let res_to = tr.as_ref().and_then(|t| t.res_to);
        let explicit = tr.as_ref().map_or([0; 6], |t| t.explicit);
        let paid = tr.as_ref().and_then(|t| t.paid);
        match (kind, self.pay_state()?) {
            (Payment::Commit, _) if let Some(p) = paid => check_spent(&p, &explicit)?,
            (
                Payment::Commit,
                PaymentPending::Window {
                    seat, commit: true, ..
                },
            ) if usize::from(seat) == by => {
                let b = self.pool_of(by)?;
                self.pay_done(by, false)?;
                check_spent(&diff(&b, &self.pool_of(by)?), &explicit)?;
            }
            (Payment::Commit, PaymentPending::Ask(s)) if usize::from(s) == by => {
                let b = self.pool_of(by)?;
                self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
                check_spent(&diff(&b, &self.pool_of(by)?), &explicit)?;
            }
            (Payment::Auto, _) if paid.is_some() => {}
            (Payment::Auto, PaymentPending::Ask(s)) if usize::from(s) == by => {
                self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            }
            (
                Payment::Auto,
                PaymentPending::Window {
                    seat, commit: true, ..
                },
            ) if usize::from(seat) == by => {
                self.pay_done(by, false)?;
            }
            (Payment::Cancel, PaymentPending::Ask(s)) if usize::from(s) == by => {
                self.auto_declined = false;
                return self.apply(by, Verb::Choose, vec![Arg::Word("no".into())]);
            }
            (
                Payment::Cancel,
                PaymentPending::Window {
                    seat,
                    abandon: true,
                    ..
                },
            ) if usize::from(seat) == by => {
                self.auto_declined = false;
                return self.pay_done(by, true);
            }
            (Payment::Cancel, PaymentPending::None)
                if self.auto_declined
                    && tr.is_none()
                    && matches!(
                        self.read()?.decision,
                        Some((_, "priority" | "attackers" | "blockers"))
                    ) =>
            {
                self.auto_declined = false;
                return Ok(());
            }
            _ => return Err(Refusal::illegal("no payment decision pending")),
        }
        res_to.map_or(Ok(()), |b| self.resolve(b))
    }
}
