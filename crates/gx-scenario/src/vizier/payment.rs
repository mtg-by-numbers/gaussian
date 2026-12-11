//! `gx-scenario::vizier::payment`: payment driving over `gx-core`
//! (`kind::PAY`, `Topic::Mana`, floating-pool validation; CR 118.12, 601.2h).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::{PaymentPending, Printed};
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

fn matches_mana_cost(pips: &gx_prog::spell::Pips, explicit: &Pool, produced: &Pool) -> bool {
    let total: u32 = pips.iter().map(|&p| u32::from(p)).sum();
    let exp_sum: u32 = explicit.iter().sum();
    let prod_sum: u32 = produced.iter().sum();
    if exp_sum > total || total > exp_sum + prod_sum {
        return false;
    }
    let flex = u32::from(pips[gx_prog::spell::SNOW]) + u32::from(pips[gx_prog::spell::GENERIC]);
    let excess: u32 = (0..6)
        .map(|i| explicit[i].saturating_sub(u32::from(pips[i])))
        .sum();
    excess <= flex && (0..6).all(|i| explicit[i] + produced[i] >= u32::from(pips[i]))
}

fn pool_can_pay(pool: &Pool, pips: &gx_prog::spell::Pips) -> bool {
    let total: u32 = pips.iter().map(|&p| u32::from(p)).sum();
    pool.iter().sum::<u32>() >= total && (0..6).all(|i| pool[i] >= u32::from(pips[i]))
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

    /// `ability printed N [producing COLOUR]`: N counts the printed lines of
    /// the face from 1 (CR 113.1), and names the activated ability on that
    /// line; past them it counts on into the abilities the face has without
    /// printing. When `producing` is set, selects the split mana ability of
    /// that line producing that mana type (CR 106.1, 605.1a).
    pub(super) fn printed(
        &mut self,
        source: &str,
        n: u32,
        producing: Option<&str>,
    ) -> Result<u8, Refusal> {
        let at = format!("${source} ability printed {n}");
        let Arg::Handle(h) = self.handle(source)? else {
            return Err(Refusal::fault("a handle"));
        };
        let i = (n as usize)
            .checked_sub(1)
            .ok_or_else(|| Refusal::invalid(at.clone()))?;
        let want = match producing {
            Some(c) => Some(
                COLOURS
                    .iter()
                    .position(|&w| w == c)
                    .map(|p| p as u8)
                    .ok_or_else(|| Refusal::invalid(format!("{at} producing {c}")))?,
            ),
            None => None,
        };
        match self.eng.printed_ability(&h, i, want) {
            Printed::Activated(k) => Ok(k),
            Printed::Other => Err(Refusal::unsupported("action:ability-kind", at)),
            Printed::Past(k) => Ok(k),
            Printed::NoColour => Err(Refusal::illegal(format!(
                "{at} does not produce {}",
                producing.unwrap_or("")
            ))),
            Printed::Missing => Err(Refusal::unsupported("action:ability-printed", at)),
        }
    }

    pub(super) fn payment_ask_for(&mut self, by: usize) -> Result<bool, Refusal> {
        Ok(matches!(
            self.pay_state()?,
            PaymentPending::Ask(seat) if usize::from(seat) == by
        ))
    }

    fn followed_by_payment(&self, at: usize, by: usize) -> bool {
        for a in self.case.actions.get(at + 1..).unwrap_or(&[]) {
            match a {
                Act::Checkpoint | Act::AssertReplay => continue,
                Act::Activate { by: p, .. } if *p == by => continue,
                Act::Payment { by: p, .. } | Act::Cancel(p) => return *p == by,
                _ => return false,
            }
        }
        false
    }

    /// Routes a top-level `Act::Activate` while a `kind::PAY` ask is pending
    /// (CR 605.3a): activates the mana ability on the open ask, records
    /// produced mana for follow-up payment actions, and leaves the ask open so
    /// the player may still pay or decline.
    pub(super) fn activate_during_ask(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let Act::Activate {
            by,
            source,
            ability,
            targets,
            costs,
            producing,
            x,
            ..
        } = a
        else {
            return Ok(());
        };
        if x.is_some() {
            return Err(Refusal::unsupported(
                "action:activate-x",
                "an activation's X",
            ));
        }
        let before = self.pool_of(*by)?;
        let index = self.printed(source, *ability, producing.as_deref())?;
        let src = self.handle(source)?;
        let mut args = vec![
            src.clone(),
            Arg::Word("ability".into()),
            Arg::Int(i64::from(index)),
        ];
        args.extend(self.target_args(targets)?);
        for (k, o) in costs {
            args.extend([Arg::Word((*k).into()), self.handle(o)?]);
        }
        self.apply(*by, Verb::Activate, args)?;
        if costs.is_empty()
            && let Arg::Handle(h) = &src
            && self.singleton_self_cost(*by, h)?
        {
            self.apply(*by, Verb::Choose, vec![src])?;
        }
        if self.open_stage()?.1 {
            self.apply(*by, Verb::Choose, vec![Arg::Word("done".into())])?;
        }
        self.close_cost_stage(*by, costs.is_empty())?;
        if self.cost_stage_pending()? {
            return Err(Refusal::illegal("incomplete cost payment"));
        }
        let added = diff(&self.pool_of(*by)?, &before);
        if self.pay.is_none() && self.followed_by_payment(at, *by) {
            self.pay = Some(PayTracker {
                seat: *by,
                before,
                ..PayTracker::default()
            });
        }
        if let Some(t) = self.pay.as_mut().filter(|t| t.seat == *by) {
            t.produced.iter_mut().zip(added).for_each(|(p, a)| *p += a);
        }
        self.auto_declined = false;
        Ok(())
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

    /// Slots of permanents referenced by `by`'s later `attack`, `block`,
    /// `activate`, `cast` cost, or `payment activate` actions (CR 508.1,
    /// 602.2, 605.3a, 702.51a).
    fn future_avoid_slots(&mut self, at: usize, by: usize) -> Vec<u16> {
        let mut aliases: Vec<&str> = Vec::new();
        for a in self.case.actions.get(at + 1..).unwrap_or(&[]) {
            match a {
                Act::Attack {
                    by: p, attackers, ..
                } if *p == by => {
                    aliases.extend(attackers.iter().map(String::as_str));
                }
                Act::Block { by: p, pairs, .. } if *p == by => {
                    aliases.extend(pairs.iter().map(|(b, _)| b.as_str()));
                }
                Act::Activate {
                    by: p,
                    source,
                    costs,
                    ..
                } if *p == by => {
                    aliases.push(source.as_str());
                    aliases.extend(costs.iter().map(|(_, o)| o.as_str()));
                }
                Act::Cast { by: p, costs, .. } if *p == by => {
                    aliases.extend(costs.iter().map(|(_, o)| o.as_str()));
                }
                Act::Payment {
                    by: p,
                    kind: Payment::Activate { source, sacrifice },
                } if *p == by => {
                    aliases.push(source.as_str());
                    aliases.extend(sacrifice.as_deref());
                }
                _ => {}
            }
        }
        let mut slots: Vec<u16> = aliases
            .into_iter()
            .filter_map(|a| match self.handle(a).ok()? {
                Arg::Handle(h) => self.eng.handle_slot(&h).and_then(|s| u16::try_from(s).ok()),
                _ => None,
            })
            .collect();
        slots.sort_unstable();
        slots.dedup();
        slots
    }

    pub(super) fn pay_auto(&mut self, at: usize, by: usize) -> Result<(), Refusal> {
        let step = self.eng.turn_step();
        let avoid = self.future_avoid_slots(at, by);
        map_eng(self.eng.pay_window_auto_avoiding(by as u8, &avoid), true)?;
        self.sync_sticky_mana(step)
    }

    /// Applies an `Activate` verb, driving any unscripted mana window through
    /// [`Self::pay_auto`] so later-needed permanents stay untapped.
    pub(super) fn apply_activate(
        &mut self,
        at: usize,
        by: usize,
        src: &Arg,
        args: Vec<Arg>,
        manual_pay: bool,
        no_costs: bool,
    ) -> Result<(), Refusal> {
        if manual_pay {
            self.eng.set_autopay(false);
        }
        let res = (|| {
            self.apply(by, Verb::Activate, args)?;
            if self.open_stage()?.1 {
                self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
            }
            if manual_pay && self.mana_window_for(by)? {
                self.pay_auto(at, by)?;
            }
            if no_costs
                && let Arg::Handle(h) = src
                && self.singleton_self_cost(by, h)?
            {
                self.apply(by, Verb::Choose, vec![src.clone()])?;
            }
            self.close_cost_stage(by, no_costs)
        })();
        if manual_pay {
            self.eng.set_autopay(true);
        }
        res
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

    pub(super) fn payment(&mut self, at: usize, by: usize, kind: &Payment) -> Result<(), Refusal> {
        match kind {
            Payment::Spend(colour) => self.pay_spend(by, colour),
            Payment::SpendFrom(colour, src) => {
                let _ = self.handle(src)?;
                self.pay_spend(by, colour)
            }
            Payment::Activate { source, sacrifice } => {
                self.pay_activate(by, source, sacrifice.as_deref())
            }
            Payment::Commit | Payment::Auto | Payment::Cancel => self.pay_finish(at, by, kind),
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
                PaymentPending::Window { seat: s, .. } | PaymentPending::Ask(s)
                    if usize::from(s) == by =>
                {
                    false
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

    fn pay_finish(&mut self, at: usize, by: usize, kind: &Payment) -> Result<(), Refusal> {
        let tr = self.pay.take();
        let res = self.pay_finish_inner(at, by, kind, tr.as_ref());
        if tr.is_some_and(|t| t.paused_autopay) {
            self.eng.set_autopay(true);
        }
        res
    }

    fn pay_finish_inner(
        &mut self,
        at: usize,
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
                self.commit_ask(by, &explicit, &produced)?;
            }
            (Payment::Auto, PaymentPending::None) if paid.is_some() => {}
            (Payment::Auto, PaymentPending::Ask(s)) if usize::from(s) == by => {
                self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            }
            (Payment::Auto, PaymentPending::Window { seat, .. }) if usize::from(seat) == by => {
                self.pay_auto(at, by)?;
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

    fn commit_ask(&mut self, by: usize, explicit: &Pool, produced: &Pool) -> Result<(), Refusal> {
        let b = self.pool_of(by)?;
        if self.decline_for_one_of_alt(by, &b, explicit, produced)? {
            if self.payment_ask_for(by)? {
                self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            } else if self.mana_window_for(by)? {
                self.pay_done(by, false)?;
            }
        } else {
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
        }
        check_spent(&diff(&b, &self.pool_of(by)?), explicit, produced)
    }

    fn ask_one_of_pips(
        &mut self,
    ) -> Result<Option<(gx_prog::spell::Pips, gx_prog::spell::Pips, bool)>, Refusal> {
        match self.eng.ask_one_of_pips() {
            Some(Ok(v)) => Ok(v),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => Err(Refusal::fault(m)),
            None => Err(Refusal::fault("no game")),
        }
    }

    /// Declines leg 0 of a `CostPart::OneOf` payment ask when the fixture's
    /// explicit/produced spend does not match leg 0 but matches leg 1 and the
    /// player's pool can pay leg 1 (CR 118.8, 118.12).
    fn decline_for_one_of_alt(
        &mut self,
        by: usize,
        pool: &Pool,
        explicit: &Pool,
        produced: &Pool,
    ) -> Result<bool, Refusal> {
        let Some((leg0, leg1, mana_only)) = self.ask_one_of_pips()? else {
            return Ok(false);
        };
        if !mana_only
            || matches_mana_cost(&leg0, explicit, produced)
            || !matches_mana_cost(&leg1, explicit, produced)
            || !pool_can_pay(pool, &leg1)
        {
            return Ok(false);
        }
        self.apply(by, Verb::Choose, vec![Arg::Word("no".into())])?;
        Ok(true)
    }

    /// Declines an optional payment, then each further leg the engine poses on
    /// the same resolving stack object: an either-or cost is one `PAY_COST` per
    /// alternative, and one cancel declines the whole of it (CR 118.12a).
    fn decline_every_leg(&mut self, by: usize) -> Result<(), Refusal> {
        let stack = self.stack_count()?;
        self.apply(by, Verb::Choose, vec![Arg::Word("no".into())])?;
        while self.pay_state()? == PaymentPending::Ask(by as u8) && self.stack_count()? == stack {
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
