//! `gx-scenario::vizier::legs`: payments offered in more than one way or
//! amount ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use super::payment::diff;
use crate::dsl::{Arg, Verb};
use crate::run::engine::{Options, PaymentPending, PendingChoice, ckind};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, Payment, PickList, Target};

/// The most option codes a probe tries.
const TRIES: usize = 16;

impl Driver<'_> {
    /// A fresh game driven to this action.
    #[cold]
    #[inline(never)]
    pub(super) fn probe(&self) -> Option<Driver<'_>> {
        let mut probe = self.fresh().ok()?;
        for (i, a) in self.case.actions[..self.at].iter().enumerate() {
            probe.act(i, a).ok()?;
        }
        probe.at = self.at;
        Some(probe)
    }

    pub(super) fn zones_of(&mut self, slots: &[usize]) -> Vec<Option<crate::dsl::Zone>> {
        let Ok(r) = self.read() else {
            return Vec::new();
        };
        let zone = |s: &usize| {
            let z = r.zones.iter().find(|z| z.2.iter().any(|o| o.slot == *s));
            z.map(|z| z.0)
        };
        slots.iter().map(zone).collect()
    }

    /// Whether the open question is a "you may" whose yes the case gives by
    /// naming what the same instruction then asks for. Not when the yes sets
    /// off an ability that targets: that is a question after it (CR 603.12).
    pub(super) fn names_under_yes(&mut self, by: usize) -> Result<bool, Refusal> {
        let yes_no = self
            .pending_choice()?
            .is_some_and(|p| p.topic == "yesno" && p.ckind == Some(ckind::FLOW));
        Ok(yes_no && self.yes_asks_more(by))
    }

    /// Whether a yes to the open question pairs `handle` with no more asked: soulbond with one creature to pair
    /// with (CR 702.95a, 702.95b).
    #[cold]
    #[inline(never)]
    pub(super) fn yes_pairs(&self, by: usize, handle: &str) -> bool {
        self.probe().is_some_and(|mut probe| {
            !probe.eng.is_paired(handle)
                && (probe.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])).is_ok()
                && probe.eng.is_paired(handle)
        })
    }

    /// Whether a yes to the open question goes on to a choice of the same
    /// instruction or of the copy it makes (CR 707.10c), not to an ability it
    /// sets off (CR 603.12).
    #[cold]
    #[inline(never)]
    pub(super) fn yes_asks_more(&self, by: usize) -> bool {
        self.probe().is_some_and(|mut probe| {
            probe
                .apply(by, Verb::Choose, vec![Arg::Word("yes".into())])
                .is_ok()
                && matches!(probe.pending_choice(), Ok(Some(p)) if p.topic != "target" || !probe.ability_on_top())
        })
    }

    fn ability_on_top(&mut self) -> bool {
        self.read().is_ok_and(|r| {
            let mut zones = r.zones.iter();
            let stack = zones.find(|z| z.0 == crate::dsl::Zone::Stack);
            stack.is_some_and(|z| z.2.last().is_some_and(|o| o.stack_ability))
        })
    }

    /// "Sacrifice a creature or discard a card": the engine offers one way to
    /// pay after the other, the case says yes and names an object. Whether that
    /// object pays the second way and not the first (CR 118.12, 608.2d).
    pub(super) fn later_leg(&mut self, at: usize, by: usize) -> Result<bool, Refusal> {
        if self.pay_state()? != PaymentPending::Ask(by as u8) {
            return Ok(false);
        }
        let named: Vec<Target> = match self.later(at).next() {
            Some(Act::Choose { by: b, value, .. }) if *b == by => vec![value.clone()],
            Some(Act::ChooseMany {
                by: b,
                picks: PickList::Targets(ts),
            }) if *b == by && !ts.is_empty() => ts.clone(),
            _ => return Ok(false),
        };
        Ok(self.way_takes(by, &named, 0) == Some(false)
            && self.way_takes(by, &named, 1) == Some(true))
    }

    /// The case pays "any number of times" or an X while a trigger resolves
    /// with payment lines alone; the engine asks the amount first (CR 118.12,
    /// 107.3). A cancel is none; else it is the amount whose cost the lines pay
    /// exactly. `true` when the line needs nothing more.
    pub(super) fn payment_amount(
        &mut self,
        at: usize,
        by: usize,
        kind: &Payment,
    ) -> Result<bool, Refusal> {
        let Some(p) = self
            .pending_choice()?
            .filter(|p| p.options == Some(Options::Payment))
        else {
            return Ok(false);
        };
        if self.read()?.decision != Some((by as u8, "choose")) {
            return Ok(false);
        }
        if *kind == Payment::Cancel {
            self.cancel_or_decline(by)?;
            return Ok(true);
        }
        let lines = 1 + self.case.actions[at + 1..]
            .iter()
            .take_while(|a| matches!(a, Act::Payment { by: b, .. } if *b == by))
            .count();
        let fits = p
            .choices
            .iter()
            .rev()
            .take(TRIES)
            .find(|&&n| n > 0 && self.pays_exactly((at, lines), by, n).unwrap_or(false));
        let Some(&n) = fits else {
            return Ok(false);
        };
        self.pay_apart(by)?;
        self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(n))])?;
        Ok(false)
    }

    /// The `N`th way (from 0) of a payment offered in several, asked one after
    /// the other: no to those before it; past the last, no to all (CR 118.12a).
    pub(super) fn choose_leg(&mut self, by: usize, n: usize) -> Result<(), Refusal> {
        let table = |d: &mut Self| -> Result<String, Refusal> {
            let r = d.read()?;
            Ok(format!("{:?} {:?}", r.seats, r.zones))
        };
        let before = table(self)?;
        // When an earlier leg was unpayable and skipped by the engine, the open
        // ask is already the leg whose pick the case names next (CR 118.12, 608.2d). Both ways to forage
        // are numbered, so there the number is the way (CR 701.61a).
        let n = if n > 0 && !self.forage_asked(by) && self.first_leg_takes_next(by) {
            0
        } else {
            n
        };
        for _ in 0..n {
            if !self.pay_ask_for(by)? {
                return Err(Refusal::illegal("no such way to pay"));
            }
            self.apply(by, Verb::Choose, vec![Arg::Word("no".into())])?;
        }
        // Once the refusal has cost something, the next question is a new offer ("repeat this process").
        if table(self)? != before {
            return Ok(());
        }
        if self.pay_ask_for(by)? {
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
        }
        Ok(())
    }

    fn first_leg_takes_next(&mut self, by: usize) -> bool {
        let named: Vec<Target> = match self.later(self.at).next() {
            Some(Act::Choose { by: b, value, .. }) if *b == by => vec![value.clone()],
            Some(Act::ChooseMany {
                by: b,
                picks: PickList::Targets(ts),
            }) if *b == by && !ts.is_empty() => ts.clone(),
            _ => return false,
        };
        self.way_takes(by, &named, 0) == Some(true)
    }

    /// Whether the case's next action names an object the open optional pick
    /// offers: the number before it is the yes, or the way, that the engine's
    /// one list has in it (CR 608.2d).
    pub(super) fn names_the_pick_next(
        &mut self,
        by: usize,
        p: &PendingChoice,
    ) -> Result<bool, Refusal> {
        if !p.done || !matches!(p.topic, "permanent" | "library") {
            return Ok(false);
        }
        let Some(Act::Choose { by: b, value, .. }) = self.later(self.at).next() else {
            return Ok(false);
        };
        if *b != by {
            return Ok(false);
        }
        let value = value.clone();
        let slots = self.object_slots(&[value]);
        Ok(slots.iter().any(|&s| super::ordinals::offers(p, s)))
    }

    /// "Search for a Forest card and a Plains card": one list in the engine, a
    /// list for each description in the suite. When the case's next list fits
    /// this search and not the game after it, the picks leave the search open
    /// (CR 701.23a). `true` when answered.
    pub(super) fn search_by_parts(
        &mut self,
        at: usize,
        by: usize,
        picks: &PickList,
    ) -> Result<bool, Refusal> {
        let PickList::Targets(now) = picks else {
            return Ok(false);
        };
        let Some(Act::ChooseMany {
            by: b,
            picks: PickList::Targets(next),
        }) = self.later(at).next()
        else {
            return Ok(false);
        };
        let (b, next) = (*b, next.clone());
        let Some(p) = self
            .pending_choice()?
            .filter(|p| p.topic == "library" && p.done && b == by && !now.is_empty())
        else {
            return Ok(false);
        };
        let (here, then) = (self.object_slots(now), self.object_slots(&next));
        let offered =
            |v: &[usize]| !v.is_empty() && v.iter().all(|&s| super::ordinals::offers(&p, s));
        if !offered(&here) || !offered(&then) || here.iter().any(|s| then.contains(s)) {
            return Ok(false);
        }
        let apart = self.probe().is_some_and(|mut probe| {
            probe.choose_targets(by, now, false).is_ok()
                && probe.choose_targets(by, &next, false).is_ok()
        });
        if apart {
            return Ok(false);
        }
        for t in now {
            let v = self.target(t)?;
            self.apply(by, Verb::Choose, vec![v])?;
        }
        self.note_explicit_slots(&here);
        Ok(true)
    }

    /// The case gives each target word a list of its own (CR 601.2c, 603.3d), and the engine asks one
    /// question for all of them, or stops asking when a list ends: the picks leave the word open
    /// when the case's next list then fits and after a closed one does not. `true` when answered.
    pub(super) fn word_before_another(
        &mut self,
        at: usize,
        by: usize,
        now: &[Target],
    ) -> Result<bool, Refusal> {
        let next = match self.later(at).next() {
            Some(Act::ChooseMany {
                by: b,
                picks: PickList::Targets(next),
            }) if *b == by => next.clone(),
            _ => return Ok(false),
        };
        if now.is_empty()
            || next.is_empty()
            || self.pending_choice()?.is_none_or(|p| p.topic != "target")
        {
            return Ok(false);
        }
        let closed = self.probe().is_some_and(|mut p| {
            p.choose_targets(by, now, false).is_ok() && p.choose_targets(by, &next, false).is_ok()
        });
        let open = !closed
            && self.probe().is_some_and(|mut p| {
                p.pick_each(by, now).is_ok() && p.choose_targets(by, &next, false).is_ok()
            });
        if !open {
            return Ok(false);
        }
        self.pick_each(by, now)?;
        let slots = self.object_slots(now);
        self.note_explicit_slots(&slots);
        Ok(true)
    }

    /// One list for target words that follow each other, a target of each (CR 601.2c): taken in
    /// order where the open word does not take the list and nothing is left to target after it.
    pub(super) fn one_for_each_word(&mut self, by: usize, now: &[Target]) -> Result<bool, Refusal> {
        let target = |p: &PendingChoice| p.topic == "target" && !p.done;
        if now.len() < 2 || !self.pending_choice()?.as_ref().is_some_and(target) {
            return Ok(false);
        }
        let listed = (self.probe()).is_some_and(|mut p| p.choose_targets(by, now, false).is_ok());
        let each = !listed
            && self.probe().is_some_and(|mut p| {
                p.pick_each(by, now).is_ok()
                    && matches!(p.pending_choice(), Ok(next) if !next.as_ref().is_some_and(target))
            });
        if each {
            self.pick_each(by, now)?;
            let slots = self.object_slots(now);
            self.note_explicit_slots(&slots);
        }
        Ok(each)
    }

    fn pick_each(&mut self, by: usize, now: &[Target]) -> Result<(), Refusal> {
        for t in now {
            let v = self.target(t)?;
            self.apply(by, Verb::Choose, vec![v])?;
        }
        Ok(())
    }

    /// Whether amount `n` takes all the mana that the payment lines make.
    fn pays_exactly(&self, (at, lines): (usize, usize), by: usize, n: u32) -> Option<bool> {
        let mut probe = self.probe()?;
        let before = probe.pool_of(by).ok()?;
        probe.pay_apart(by).ok()?;
        probe
            .apply(by, Verb::Choose, vec![Arg::Int(i64::from(n))])
            .ok()?;
        for i in at..at + lines {
            let Act::Payment { by: b, kind } = self.case.actions.get(i)? else {
                return None;
            };
            probe.payment(i, *b, kind).ok()?;
        }
        Some(diff(&probe.pool_of(by).ok()?, &before) == [0; 6])
    }

    /// "Add {R} or {G}": the suite numbers a colour from white, the engine the
    /// two on offer. The option that adds the colour of number `n` (CR 105.1,
    /// 106.1a), when `n` is no option's own number.
    pub(super) fn colour_of_option(
        &mut self,
        p: &PendingChoice,
        n: i64,
    ) -> Result<Option<i64>, Refusal> {
        let Some(colour) = usize::try_from(n - 1).ok().filter(|&c| c < 6) else {
            return Ok(None);
        };
        if p.options != Some(Options::OneOf)
            || p.ckind != Some(ckind::OPTION)
            || colour < p.choices.len()
        {
            return Ok(None);
        }
        let Some((seat, _)) = self.read()?.decision else {
            return Ok(None);
        };
        let by = usize::from(seat);
        let adds = |code: u32| -> Option<bool> {
            let mut probe = self.probe()?;
            let before = probe.pool_of(by).ok()?;
            probe
                .apply(by, Verb::Choose, vec![Arg::Int(i64::from(code))])
                .ok()?;
            Some(diff(&probe.pool_of(by).ok()?, &before)[colour] > 0)
        };
        Ok(p.choices
            .iter()
            .find(|&&c| adds(c) == Some(true))
            .map(|&c| i64::from(c)))
    }
}
