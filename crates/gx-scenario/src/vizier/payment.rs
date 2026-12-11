//! `gx-scenario::vizier::payment`: payment driving over `gx-core`
//! (`kind::PAY`, `Topic::Mana`, floating-pool validation; CR 118.12, 601.2h).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::PaymentPending;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, COLOURS, Payment};

type Pool = [u32; 6];
pub(super) type Prep = (usize, Pool, bool, Pool);

/// Bookkeeping for an in-progress payment sequence.
#[derive(Default)]
pub(super) struct PayTracker {
    seat: usize,
    before: Pool,
    explicit: Pool,
    produced: Pool,
    planned: Pool,
    paid: Option<Pool>,
    res_to: Option<usize>,
    paused_autopay: bool,
}

fn diff(a: &Pool, b: &Pool) -> Pool {
    core::array::from_fn(|i| a[i].saturating_sub(b[i]))
}

fn check_spent(actual: &Pool, explicit: &Pool, produced: &Pool) -> Result<(), Refusal> {
    let sum = |p: &Pool| -> u32 { p.iter().sum() };
    if sum(actual) > sum(explicit) + sum(produced) {
        return Err(Refusal::illegal("unchosen floating mana cannot pay"));
    }
    if sum(explicit) > sum(actual) {
        return Err(Refusal::illegal("excess chosen mana for payment"));
    }
    if (0..6).any(|i| actual[i] < explicit[i]) {
        return Err(Refusal::unsupported(
            "action:payment-spend-choice",
            "colour choice",
        ));
    }
    if (0..6).any(|i| actual[i] > explicit[i] + produced[i]) {
        return Err(Refusal::illegal("unchosen floating mana cannot pay"));
    }
    Ok(())
}

fn map_eng(r: Option<Result<(), RunRefusal>>, ill: bool) -> Result<(), Refusal> {
    r.ok_or_else(|| Refusal::fault("no game"))?
        .map_err(|e| match e {
            RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
            RunRefusal::Refused(m) if ill => Refusal::illegal(m),
            RunRefusal::Refused(m) => Refusal::fault(m),
        })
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

    pub(super) fn pool_of(&mut self, seat: usize) -> Result<Pool, Refusal> {
        self.eng
            .pool_by_colour(seat as u8)
            .ok_or_else(|| Refusal::fault("no game"))
    }

    pub(super) fn mana_window_for(&mut self, by: usize) -> Result<bool, Refusal> {
        Ok(matches!(
            self.pay_state()?,
            PaymentPending::Window { seat, .. } if usize::from(seat) == by
        ))
    }

    pub(super) fn next_pays_or_cancels(&self, at: usize, by: usize) -> bool {
        for a in self.case.actions.get(at + 1..).unwrap_or(&[]) {
            match a {
                Act::Checkpoint | Act::AssertReplay => continue,
                Act::Payment { by: p, .. } | Act::Cancel(p) => return *p == by,
                _ => return false,
            }
        }
        false
    }

    pub(super) fn pay_auto(&mut self, by: usize) -> Result<(), Refusal> {
        let step = self.eng.turn_step();
        map_eng(self.eng.pay_window_auto(by as u8), true)?;
        self.sync_sticky_mana(step)
    }

    fn pay_done(&mut self, by: usize, abandon: bool) -> Result<(), Refusal> {
        let step = self.eng.turn_step();
        map_eng(self.eng.pay_window_done(by as u8, abandon), true)?;
        self.sync_sticky_mana(step)
    }

    pub(super) fn sync_sticky_mana(&mut self, before: Option<(u32, u8)>) -> Result<(), Refusal> {
        if before.is_none() || self.sticky_mana.iter().all(|p| *p == [0; 6]) {
            return Ok(());
        }
        let changed = self.eng.turn_step() != before;
        for s in 0..self.sticky_mana.len() {
            if self.sticky_mana[s] == [0; 6] {
                continue;
            }
            let pool = self.pool_of(s)?;
            if !changed {
                self.sticky_mana[s]
                    .iter_mut()
                    .zip(&pool)
                    .for_each(|(st, &c)| *st = (*st).min(c));
                continue;
            }
            let missing = diff(&self.sticky_mana[s], &pool);
            if missing != [0; 6] {
                map_eng(self.eng.add_pool_mana(s as u8, &missing), false)?;
            }
        }
        Ok(())
    }

    fn scan_payment(&self, at: usize, by: usize) -> (bool, bool, bool, Pool) {
        let (mut act, mut sp, mut auto0, mut first, mut pl) = (false, false, false, true, [0; 6]);
        for a in self.case.actions.get(at + 1..).unwrap_or(&[]) {
            match a {
                Act::Checkpoint | Act::AssertReplay => continue,
                Act::Payment { by: p, kind } if *p == by => {
                    match kind {
                        Payment::Activate { .. } => act = true,
                        Payment::Spend(c) | Payment::SpendFrom(c, _) => {
                            sp = true;
                            if let Some(i) = COLOURS.iter().position(|&k| k == c) {
                                pl[i] += 1;
                            }
                        }
                        Payment::Auto if first => auto0 = true,
                        _ => {}
                    }
                    first = false;
                    if matches!(kind, Payment::Commit | Payment::Auto | Payment::Cancel) {
                        break;
                    }
                }
                _ => break,
            }
        }
        (act, sp, auto0, pl)
    }

    pub(super) fn begin_pay(&mut self, at: usize, by: usize) -> Result<Option<Prep>, Refusal> {
        let (has_act, has_spend, first_auto, planned) = self.scan_payment(at, by);
        if !has_act && !has_spend && !first_auto {
            return Ok(None);
        }
        let before = self.pool_of(by)?;
        if first_auto && !has_act && !has_spend && before != [0; 6] {
            return Ok(None);
        }
        // A lone `payment auto` follows: the window stays open for the adapter's
        // own ordering (`pay_window_auto`), not the engine's (CR 605.3b).
        let paused = has_act || !has_spend;
        if paused {
            self.eng.set_autopay(false);
        }
        Ok(Some((by, before, paused, planned)))
    }

    pub(super) fn finish_or_resolve(
        &mut self,
        prep: Option<Prep>,
        res_to: Option<usize>,
    ) -> Result<(), Refusal> {
        let Some((by, before, paused, planned)) = prep else {
            if let Some(b) = res_to {
                if self.stack_count()? > b {
                    self.snapshot_auto_choice()?;
                }
                return self.resolve(b);
            }
            return Ok(());
        };
        if matches!(self.pay_state()?, PaymentPending::Ask(_)) {
            if paused {
                self.eng.set_autopay(true);
            }
            return Ok(());
        }
        let paid = match self.pay_state()? {
            PaymentPending::Window { seat, .. } if usize::from(seat) == by => None,
            _ => {
                if paused {
                    self.eng.set_autopay(true);
                }
                Some(diff(&before, &self.pool_of(by)?))
            }
        };
        self.pay = Some(PayTracker {
            seat: by,
            before,
            planned,
            paid,
            res_to,
            paused_autopay: paused && paid.is_none(),
            ..PayTracker::default()
        });
        Ok(())
    }

    pub(super) fn payment(&mut self, by: usize, kind: &Payment) -> Result<(), Refusal> {
        match kind {
            Payment::Spend(colour) => self.pay_spend(by, colour),
            Payment::SpendFrom(colour, src) => {
                let _ = self.handle(src)?;
                self.pay_spend(by, colour)
            }
            Payment::Activate { source, sacrifice } => {
                self.pay_activate(by, source, sacrifice.as_deref())
            }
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
        if t.explicit[c] > t.before[c] + t.produced[c] {
            return Err(Refusal::illegal("insufficient floating mana to spend"));
        }
        self.auto_declined = false;
        Ok(())
    }

    fn pay_activate(&mut self, by: usize, src: &str, sac: Option<&str>) -> Result<(), Refusal> {
        let h_of = |a: &str| match self.handle(a)? {
            Arg::Handle(h) => Ok(h),
            _ => Err(Refusal::fault("a handle")),
        };
        let (src_h, sac_h) = (h_of(src)?, sac.map(h_of).transpose()?);
        if self.pay.is_none() {
            let before = self.pool_of(by)?;
            let paused = match self.pay_state()? {
                PaymentPending::Window { seat: s, .. } if usize::from(s) == by => false,
                PaymentPending::Ask(s) if usize::from(s) == by => {
                    self.eng.set_autopay(false);
                    if let Err(e) = self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())]) {
                        self.eng.set_autopay(true);
                        return Err(e);
                    }
                    true
                }
                _ => return Err(Refusal::illegal("no payment is pending")),
            };
            self.pay = Some(PayTracker {
                seat: by,
                before,
                paused_autopay: paused,
                ..Default::default()
            });
        }
        let pl = self
            .pay
            .as_ref()
            .filter(|t| t.seat == by)
            .map(|t| t.planned)
            .ok_or_else(|| Refusal::illegal("wrong player for payment activate"))?;
        let (before_act, step) = (self.pool_of(by)?, self.eng.turn_step());
        map_eng(
            self.eng
                .pay_window_activate(by as u8, &src_h, sac_h.as_deref(), &pl),
            true,
        )?;
        self.sync_sticky_mana(step)?;
        let added = diff(&self.pool_of(by)?, &before_act);
        if let Some(t) = self.pay.as_mut() {
            t.produced.iter_mut().zip(added).for_each(|(p, a)| *p += a);
        }
        self.auto_declined = false;
        Ok(())
    }

    fn pay_finish(&mut self, by: usize, kind: &Payment) -> Result<(), Refusal> {
        let tr = self.pay.take();
        let res = self.pay_finish_inner(by, kind, tr.as_ref());
        if tr.is_some_and(|t| t.paused_autopay) {
            self.eng.set_autopay(true);
        }
        res
    }

    fn pay_finish_inner(
        &mut self,
        by: usize,
        kind: &Payment,
        tr: Option<&PayTracker>,
    ) -> Result<(), Refusal> {
        if tr.is_some_and(|t| t.seat != by) {
            return Err(Refusal::illegal("wrong player for payment"));
        }
        let res_to = tr.and_then(|t| t.res_to);
        let explicit = tr.map_or([0; 6], |t| t.explicit);
        let produced = tr.map_or([0; 6], |t| t.produced);
        let paid = match tr {
            Some(t) if t.paid.is_some() => t.paid,
            Some(t) => Some(diff(
                &core::array::from_fn(|i| t.before[i] + t.produced[i]),
                &self.pool_of(by)?,
            )),
            None => None,
        };
        match (kind, self.pay_state()?) {
            (Payment::Commit, PaymentPending::None) if let Some(p) = paid => {
                check_spent(&p, &explicit, &produced)?
            }
            (
                Payment::Commit,
                PaymentPending::Window {
                    seat, commit: true, ..
                },
            ) if usize::from(seat) == by => {
                let b = self.pool_of(by)?;
                self.pay_done(by, false)?;
                check_spent(&diff(&b, &self.pool_of(by)?), &explicit, &produced)?;
            }
            (Payment::Commit, PaymentPending::Ask(s)) if usize::from(s) == by => {
                let b = self.pool_of(by)?;
                self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
                check_spent(&diff(&b, &self.pool_of(by)?), &explicit, &produced)?;
            }
            (Payment::Auto, PaymentPending::None) if paid.is_some() => {}
            (Payment::Auto, PaymentPending::Ask(s)) if usize::from(s) == by => {
                self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            }
            (Payment::Auto, PaymentPending::Window { seat, .. }) if usize::from(seat) == by => {
                self.pay_auto(by)?;
            }
            (Payment::Cancel, PaymentPending::Ask(s)) if usize::from(s) == by => {
                self.auto_declined = false;
                return self.decline_every_leg(by);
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
                        Some((_, "priority" | "attackers" | "blockers" | "choose"))
                    ) =>
            {
                self.auto_declined = false;
                return Ok(());
            }
            _ => return Err(Refusal::illegal("no payment decision pending")),
        }
        res_to.map_or(Ok(()), |b| self.resolve(b))
    }

    /// Declines an optional payment, then each further leg the engine poses on
    /// the same resolving stack object: an either-or cost is one `PAY_COST` per
    /// alternative, and one cancel declines the whole of it (CR 118.12a).
    fn decline_every_leg(&mut self, by: usize) -> Result<(), Refusal> {
        let (stack, _) = self.pass_snapshot()?;
        self.apply(by, Verb::Choose, vec![Arg::Word("no".into())])?;
        while self.pay_state()? == PaymentPending::Ask(by as u8) && self.pass_snapshot()?.0 == stack
        {
            self.apply(by, Verb::Choose, vec![Arg::Word("no".into())])?;
        }
        Ok(())
    }

    pub(super) fn cancel(&mut self, by: usize) -> Result<(), Refusal> {
        let step = self.eng.turn_step();
        let res = match self.eng.cancel_decision(by as u8) {
            Some(Ok(())) => self.sync_sticky_mana(step),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("action:cancel", m)),
            Some(Err(RunRefusal::Refused(m))) => Err(Refusal::illegal(m)),
            None => Err(Refusal::fault("no game")),
        };
        if self.pay.take().is_some_and(|t| t.paused_autopay) {
            self.eng.set_autopay(true);
        }
        res
    }
}
