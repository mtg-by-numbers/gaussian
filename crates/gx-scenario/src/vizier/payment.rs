//! `gx-scenario::vizier::payment`: payment driving over `gx-core`
//! (`kind::PAY`, `Topic::Mana`, floating-pool validation; CR 118.12, 601.2h).

use super::Driver;
use super::held::Held;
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

pub(super) fn diff(a: &Pool, b: &Pool) -> Pool {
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

fn pips_match(cost: &[u8; 8], pure_mana: bool, explicit: &Pool, produced: &Pool) -> bool {
    if !pure_mana {
        return false;
    }
    let total: u32 = cost.iter().map(|&p| u32::from(p)).sum();
    let exp: u32 = explicit.iter().sum();
    let avail: u32 = exp + produced.iter().sum::<u32>();
    exp <= total
        && total <= avail
        && (0..6).all(|i| u32::from(cost[i]) <= explicit[i] + produced[i])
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
    pub(super) fn pay_state(&mut self) -> Result<PaymentPending, Refusal> {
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

    /// Whether `by`'s mana window is open and the mana in the pool pays as it stands.
    pub(super) fn pool_pays(&mut self, by: usize) -> Result<bool, Refusal> {
        Ok(matches!(
            self.pay_state()?,
            PaymentPending::Window { seat, commit: true, .. } if usize::from(seat) == by
        ))
    }

    pub(super) fn pay_ask_for(&mut self, by: usize) -> Result<bool, Refusal> {
        Ok(matches!(
            self.pay_state()?,
            PaymentPending::Ask(seat) if usize::from(seat) == by
        ))
    }

    pub(super) fn note_pay_produced(&mut self, by: usize, before: &Pool) -> Result<(), Refusal> {
        let added = diff(&self.pool_of(by)?, before);
        if let Some(t) = self.pay.as_mut().filter(|t| t.seat == by) {
            t.produced.iter_mut().zip(added).for_each(|(p, a)| *p += a);
        }
        Ok(())
    }

    /// Snapshot `(stack_count, priority_passes)` before a priority pass.
    pub(super) fn pass_snapshot(&mut self) -> Result<(usize, u8), Refusal> {
        let r = self.read()?;
        let stack = r
            .zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Stack)
            .map_or(0, |z| z.2.len());
        Ok((stack, r.priority_passes))
    }

    /// Whether a priority pass with a non-empty stack began resolving the top
    /// stack object without posing a payment decision: the stack shrank, a
    /// replacement trigger reset priority passes, or resolution transitioned
    /// directly to a non-payment `Choose` / `TriggerOrder` after auto-declining
    /// an unpayable optional cost (CR 118.12).
    pub(super) fn pass_started_resolution(
        &mut self,
        (stack_before, passes_before): (usize, u8),
    ) -> Result<bool, Refusal> {
        if stack_before == 0 || self.pay_state()? != PaymentPending::None {
            return Ok(false);
        }
        let r = self.read()?;
        let stack_after = r
            .zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Stack)
            .map_or(0, |z| z.2.len());
        Ok(stack_after < stack_before
            || matches!(r.decision, Some((_, "choose" | "trigger-order")))
            || (matches!(r.decision, Some((_, "priority"))) && r.priority_passes <= passes_before))
    }

    pub(super) fn pay_none(&mut self) -> Result<bool, Refusal> {
        Ok(self.pay_state()? == PaymentPending::None)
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
    pub(super) fn future_avoid_slots(&mut self, at: usize, by: usize) -> Vec<u16> {
        let mut aliases: Vec<&str> = Vec::new();
        for a in self.case.actions.get(at + 1..).unwrap_or(&[]) {
            match a {
                Act::Attack {
                    by: p, attackers, ..
                } if *p == by => {
                    aliases.extend(attackers.iter().map(|(x, _)| x.as_str()));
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
        let mut avoid = self.future_avoid_slots(at, by);
        avoid.extend(self.held_slots());
        let later = self.later_pips(at, by);
        self.eng.set_flex_later(later);
        map_eng(self.eng.pay_window_auto_avoiding(by as u8, &avoid), true)?;
        self.sync_sticky_mana(step)
    }

    /// Applies an `Activate` verb, driving any unscripted mana window through
    /// [`Self::pay_auto`] so later-needed permanents stay untapped, and answers
    /// what the engine asks from what the case named ([`Held`]). A window the
    /// case pays itself leaves the rest held ([`Self::close_held`]).
    pub(super) fn apply_activate(
        &mut self,
        at: usize,
        by: usize,
        (src, held): (&Arg, Held),
        args: Vec<Arg>,
        manual_pay: bool,
    ) -> Result<(), Refusal> {
        if manual_pay {
            self.eng.set_autopay(false);
        }
        let no_costs = !held.named();
        let outer = self.held.replace(held);
        let res = (|| {
            self.apply(by, Verb::Activate, args)?;
            self.feed_held()?;
            if self.open_stage()?.1 {
                self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
                self.feed_held()?;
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
            if self.mana_window_for(by)? {
                return Ok(());
            }
            self.close_held()
        })();
        if manual_pay {
            self.eng.set_autopay(true);
        }
        if res.is_err() || self.held.is_none() {
            self.held = outer;
        }
        res
    }

    /// Ends `holds_choice_payment`: a window that the choice opened stays without automatic
    /// payment until the case's payment ends it.
    pub(super) fn keep_choice_payment(&mut self, by: usize) -> Result<(), Refusal> {
        if !self.mana_window_for(by)? {
            self.eng.set_autopay(true);
            return Ok(());
        }
        self.pay = Some(PayTracker {
            seat: by,
            before: self.pool_of(by)?,
            paused_autopay: true,
            ..PayTracker::default()
        });
        Ok(())
    }

    pub(super) fn pay_done(&mut self, by: usize, abandon: bool) -> Result<(), Refusal> {
        let step = self.eng.turn_step();
        map_eng(self.eng.pay_window_done(by as u8, abandon), true)?;
        self.eng.spend_unasked();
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

    /// What `by`'s `payment` lines after `at` hold: an activation, a spend, an
    /// `auto` first, the units spent, and an `auto` that ends the list.
    fn scan_payment(&self, at: usize, by: usize) -> (bool, bool, bool, Pool, bool) {
        let (mut act, mut sp, mut auto0, mut first, mut pl) = (false, false, false, true, [0; 6]);
        let mut tail = false;
        for a in self.case.actions.get(at + 1..).unwrap_or(&[]) {
            match a {
                Act::Checkpoint | Act::AssertReplay => continue,
                // Answered as the cast is begun; it pays nothing.
                Act::Payment {
                    kind: Payment::Splice(_),
                    ..
                } => continue,
                Act::Payment { by: p, kind } if *p == by => {
                    match kind {
                        Payment::Activate { .. } => act = true,
                        Payment::Spend(c) | Payment::SpendFrom(c, _) | Payment::SpendFor(c, _) => {
                            sp = true;
                            if let Some(i) = COLOURS.iter().position(|&k| k == c) {
                                pl[i] += 1;
                            }
                        }
                        Payment::Auto if first => auto0 = true,
                        Payment::Auto => tail = true,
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
        (act, sp, auto0, pl, tail)
    }

    pub(super) fn begin_pay(&mut self, at: usize, by: usize) -> Result<Option<Prep>, Refusal> {
        let (has_act, has_spend, first_auto, planned, tail_auto) = self.scan_payment(at, by);
        if !has_act && !has_spend && !first_auto {
            return Ok(None);
        }
        let before = self.pool_of(by)?;
        if first_auto && !has_act && !has_spend && before != [0; 6] {
            return Ok(None);
        }
        // A lone `payment auto` follows: the window stays open for the adapter's
        // own ordering (`pay_window_auto`), not the engine's (CR 605.3b).
        // Units named and then `auto`: the named units pay first and the rest
        // is paid from the pool and the sources, so the window stays open too.
        let paused = has_act || !has_spend || tail_auto;
        if paused {
            self.eng.set_autopay(false);
        }
        Ok(Some((by, before, paused, planned)))
    }

    pub(super) fn finish_or_resolve(
        &mut self,
        at: usize,
        prep: Option<Prep>,
        res_to: Option<usize>,
    ) -> Result<(), Refusal> {
        let Some((by, before, paused, planned)) = prep else {
            if let Some(b) = res_to {
                if self.stack_count()? > b {
                    self.snapshot_auto_choice()?;
                }
                self.resolve(Some(at), b)?;
                if b > 0
                    && self.resume_to.is_none()
                    && self.at_priority()?
                    && self.stack_count()? > 0
                    && self.should_settle_before_next(at, true)
                {
                    self.resolve(Some(at), 0)?;
                }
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

    /// Opens the case's own payment of an amount just named (CR 118.12): the
    /// spell's tracker, if one is still there, has nothing left to pay.
    pub(super) fn pay_apart(&mut self, by: usize) -> Result<(), Refusal> {
        self.eng.set_autopay(false);
        self.pay = Some(PayTracker {
            seat: by,
            before: self.pool_of(by)?,
            res_to: self.pay.as_ref().and_then(|t| t.res_to),
            paused_autopay: true,
            ..PayTracker::default()
        });
        Ok(())
    }

    pub(super) fn payment(&mut self, at: usize, by: usize, kind: &Payment) -> Result<(), Refusal> {
        match kind {
            Payment::Splice(_) => self.spliced_at(at),
            Payment::Spend(colour) => self.pay_spend(by, colour),
            Payment::SpendFrom(colour, src) => {
                let _ = self.handle(src)?;
                self.pay_spend(by, colour)
            }
            Payment::SpendFor(colour, n) => {
                self.pays_requirement(at, by, colour, *n)?;
                self.pay_spend(by, colour)
            }
            Payment::Activate { source, sacrifice } => {
                self.pay_activate(by, source, sacrifice.as_deref())
            }
            Payment::Cancel if self.backs_out(by)? => self.back_out(by),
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
            match self.pay_state()? {
                PaymentPending::Window { seat: s, .. } | PaymentPending::Ask(s)
                    if usize::from(s) == by => {}
                _ => return Err(Refusal::illegal("no payment is pending")),
            }
            self.pay = Some(PayTracker {
                seat: by,
                before,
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
        self.made_by(by, src, &before_act)?;
        let added = diff(&self.pool_of(by)?, &before_act);
        if let Some(t) = self.pay.as_mut() {
            t.produced.iter_mut().zip(added).for_each(|(p, a)| *p += a);
        }
        self.auto_declined = false;
        Ok(())
    }

    fn pay_finish(&mut self, at: usize, by: usize, kind: &Payment) -> Result<(), Refusal> {
        let tr = self.pay.take();
        let res = if self.cast_already_paid(kind, tr.as_ref())? {
            Ok(())
        } else {
            self.pay_finish_inner(at, by, kind, tr.as_ref())
        };
        if tr.is_some_and(|t| t.paused_autopay) {
            self.eng.set_autopay(true);
        }
        res
    }

    /// A `begin_cast` whose cast is already paid and on the stack leaves
    /// `auto` nothing to pay (CR 601.2h-i): nothing is passed on the way.
    fn cast_already_paid(
        &mut self,
        kind: &Payment,
        tr: Option<&PayTracker>,
    ) -> Result<bool, Refusal> {
        Ok(*kind == Payment::Auto
            && tr.is_none()
            && self.begun
            && self.pay_none()?
            && self.at_priority()?
            && self.stack_count()? > 0)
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
        if *kind != Payment::Cancel
            && let Some(t) = tr
        {
            self.spend_named(by, t)?;
        }
        self.ask_payment(by, kind, tr.map(|t| (t.explicit, t.produced)))?;
        let res_to = tr.and_then(|t| t.res_to);
        let explicit = tr.map_or([0; 6], |t| t.explicit);
        let produced = tr.map_or([0; 6], |t| t.produced);
        let paid = tr.map(|t| self.paid_by(by, t)).transpose()?;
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
                self.commit_window(by, &explicit, &produced)?;
            }
            (Payment::Commit, PaymentPending::Ask(s)) if usize::from(s) == by => {
                self.commit_pay_ask(by, &explicit, &produced)?;
            }
            (Payment::Auto, PaymentPending::None) if paid.is_some() => {}
            (Payment::Auto, PaymentPending::Ask(s)) if usize::from(s) == by => {
                self.accept_ask(at, by, (&explicit, &produced))?;
            }
            (Payment::Auto, PaymentPending::Window { seat, .. }) if usize::from(seat) == by => {
                self.named_then_auto(at, by, (&explicit, &produced))?;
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
                if tr.is_none() && self.declined_unasked()? =>
            {
                self.auto_declined = false;
                return Ok(());
            }
            _ => return Err(Refusal::illegal("no payment decision pending")),
        }
        self.close_paid(by, kind)?;
        res_to.map_or(Ok(()), |b| self.resolve(Some(at), b))
    }

    /// What the payment left open: the block's costs still held, once no mana
    /// window is open, and the legs with one object (CR 601.2h).
    fn close_paid(&mut self, by: usize, kind: &Payment) -> Result<(), Refusal> {
        if !self.mana_window_for(by)? {
            self.close_held()?;
        }
        self.close_sole_legs(by, kind)
    }

    /// The mana the payment that `t` follows has taken from the pool.
    fn paid_by(&mut self, by: usize, t: &PayTracker) -> Result<Pool, Refusal> {
        if let Some(p) = t.paid {
            return Ok(p);
        }
        let had = core::array::from_fn(|i| t.before[i] + t.produced[i]);
        Ok(diff(&had, &self.pool_of(by)?))
    }

    /// Whether the engine declined the cost by itself, as nobody could pay it, and has gone on.
    fn declined_unasked(&mut self) -> Result<bool, Refusal> {
        let on = [
            "priority",
            "attackers",
            "blockers",
            "choose",
            "trigger-order",
        ];
        Ok(self.auto_declined
            && (self.read()?.decision).is_some_and(|(_, what)| on.contains(&what)))
    }

    /// Answers which mana is spent, asked once the last source is tapped: the units the case
    /// names (CR 118.3a, 601.2h).
    fn spend_named(&mut self, by: usize, t: &PayTracker) -> Result<(), Refusal> {
        if self.eng.spend_open().is_none_or(|r| !matches!(r, Ok(true))) {
            return Ok(());
        }
        let named = core::array::from_fn(|i| t.explicit[i] + t.produced[i]);
        let held = self.hold_unnamed(by, &named)?;
        self.eng.spend_unasked();
        if let Some(held) = held {
            self.put_back(by, held)?;
        }
        Ok(())
    }

    /// Commits a mana window: pays from the named units only (CR 601.2h).
    fn commit_window(
        &mut self,
        by: usize,
        explicit: &Pool,
        produced: &Pool,
    ) -> Result<(), Refusal> {
        let b = self.pool_of(by)?;
        let named = core::array::from_fn(|i| explicit[i] + produced[i]);
        let held = self.hold_unnamed(by, &named)?;
        let done = self.pay_done(by, false);
        if let Some(held) = held {
            self.put_back(by, held)?;
        }
        done?;
        check_spent(&diff(&b, &self.pool_of(by)?), explicit, produced)
    }

    /// Says yes to a payment asked of `by` (CR 118.12) and makes it.
    pub(super) fn accept_ask(
        &mut self,
        at: usize,
        by: usize,
        named: (&Pool, &Pool),
    ) -> Result<(), Refusal> {
        self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
        self.pick_pay_half(by)?;
        // A cost the engine's rule leaves to the player (a counter to remove).
        if self.mana_window_for(by)? {
            self.named_then_auto(at, by, named)?;
        }
        Ok(())
    }

    /// Spends the units named so far (CR 601.2h) from an open window, then pays
    /// the rest of the cost from the pool and then the sources.
    fn named_then_auto(
        &mut self,
        at: usize,
        by: usize,
        (explicit, produced): (&Pool, &Pool),
    ) -> Result<(), Refusal> {
        let named: Pool = core::array::from_fn(|i| explicit[i] + produced[i]);
        if named != [0; 6] {
            self.commit_named(by, &named)?;
        }
        if self.mana_window_for(by)? {
            self.pay_auto(at, by)?;
        }
        Ok(())
    }

    fn commit_named(&mut self, by: usize, named: &Pool) -> Result<(), Refusal> {
        let held = self.hold_unnamed(by, named)?;
        let done = self.pay_done(by, false);
        if let Some(held) = held {
            self.put_back(by, held)?;
        }
        // A window the named units cannot close stays open for the rest.
        done.or_else(|e| {
            if self.mana_window_for(by)? {
                Ok(())
            } else {
                Err(e)
            }
        })
    }

    /// Commits a `kind::PAY` ask, declining leg 0 of a `CostPart::OneOf` when
    /// the fixture's explicit spend selects leg 1 instead (CR 118.8, 118.12).
    fn commit_pay_ask(
        &mut self,
        by: usize,
        explicit: &Pool,
        produced: &Pool,
    ) -> Result<(), Refusal> {
        let b = self.pool_of(by)?;
        let named = core::array::from_fn(|i| explicit[i] + produced[i]);
        let held = self.hold_unnamed(by, &named)?;
        let res = self.commit_pay_ask_held(by, explicit, produced);
        if let Some(held) = held {
            self.put_back(by, held)?;
        }
        res?;
        check_spent(&diff(&b, &self.pool_of(by)?), explicit, produced)
    }

    fn commit_pay_ask_held(
        &mut self,
        by: usize,
        explicit: &Pool,
        produced: &Pool,
    ) -> Result<(), Refusal> {
        let advance = match self.eng.pay_ask_one_of() {
            Some(Ok(Some(one))) => {
                !pips_match(&one.leg0.0, one.leg0.1, explicit, produced)
                    && pips_match(&one.leg1.0, one.leg1.1, explicit, produced)
            }
            Some(Ok(None)) | None => false,
            Some(Err(RunRefusal::NotImpl(m))) => {
                return Err(Refusal::unsupported("engine:not-impl", m));
            }
            Some(Err(RunRefusal::Refused(m))) => return Err(Refusal::fault(m)),
        };
        if advance {
            self.apply(by, Verb::Choose, vec![Arg::Word("no".into())])?;
            match self.pay_state()? {
                PaymentPending::Ask(s) if usize::from(s) == by => {
                    self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
                }
                PaymentPending::Window {
                    seat, commit: true, ..
                } if usize::from(seat) == by => {
                    self.pay_done(by, false)?;
                }
                PaymentPending::None => {}
                _ => return Err(Refusal::illegal("no payment decision pending")),
            }
        } else {
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            // A symbol two held colours pay asks which (CR 107.4e): the unnamed
            // units are held back, so the engine lists the named colour's half.
            self.pick_pay_half(by)?;
        }
        Ok(())
    }

    /// Declines an optional payment, then each further leg the engine poses on
    /// the same resolving stack object: an either-or cost is one `PAY_COST` per
    /// alternative, and one cancel declines the whole of it (CR 118.12a).
    pub(super) fn decline_every_leg(&mut self, by: usize) -> Result<(), Refusal> {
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
