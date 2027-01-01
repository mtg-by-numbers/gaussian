//! Answers the engine poses between an action and its payment: the colour an
//! optional payment is first, and a modal ability's modes and targets
//! (docs/compliance.md#driving).

use super::Driver;
use super::drive::PASSES;
use crate::dsl::{Arg, Verb, Zone};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, Payment, Target};

type Pool = [u32; 6];

impl Driver<'_> {
    /// Brings the engine to the payment a case's `payment` action answers: a
    /// payment with nothing spent so far waits for the trigger that poses it,
    /// then answers its colour pick. `spent` is `(explicit, produced)`.
    pub(super) fn ask_payment(
        &mut self,
        by: usize,
        kind: &Payment,
        spent: Option<(Pool, Pool)>,
    ) -> Result<(), Refusal> {
        if spent.is_none() {
            self.resolve_to_payment(kind)?;
        }
        self.pick_pay_option(by, kind, spent)
    }

    /// Whether the case's next step is `payment auto` of `by`: the window waits for it.
    pub(super) fn auto_follows(&self, at: usize, by: usize) -> bool {
        let mut next = self.case.actions.iter().skip(at + 1);
        let auto = |a: &Act| matches!(a, Act::Payment { by: p, kind: Payment::Auto } if *p == by);
        next.find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay))
            .is_some_and(auto)
    }

    /// Whether `a` is a choice after which the same seat pays in the case's own steps, so the engine's
    /// automatic payment waits for them, as it does after a cast ([`Self::begin_pay`]; CR 601.2g).
    pub(super) fn holds_choice_payment(&mut self, at: usize, a: &Act) -> Option<usize> {
        let free = !self.begun && self.pay.is_none();
        let chooser = chooser(a).or(match a {
            // The amount named for an offered payment (CR 107.3, 118.12) is answered before its
            // payment, as a choice is.
            Act::Variables { by, .. } => Some(*by),
            _ => None,
        });
        let by = chooser.filter(|&by| free && self.next_pays_or_cancels(at, by))?;
        self.eng.set_autopay(false);
        Some(by)
    }

    /// Completes an open mana/convoke window after a `Choose` action starts or
    /// advances a resolving `MAY` cast (CR 601.2h, 702.35a, 702.51a), unless
    /// the fixture scripts payment or cancel actions next.
    pub(super) fn settle_choose_mana(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let Some(by) = chooser(a) else {
            return Ok(());
        };
        if !self.next_pays_or_cancels(at, by) && self.mana_window_for(by)? {
            let cast = self.spell_on_top()?;
            self.pay_auto(at, by)?;
            // A cost nobody can pay takes the cast back (CR 601.2h, 734.1), and the engine
            // says nothing of it: the choice that cast it is refused.
            if let Some(card) = cast
                && !self.on_stack_or_battlefield(&card)?
            {
                return Err(Refusal::illegal("the cost of the cast cannot be paid"));
            }
        }
        Ok(())
    }

    /// A handle of the card that is the top spell of the stack.
    fn spell_on_top(&mut self) -> Result<Option<String>, Refusal> {
        let read = self.read()?;
        Ok((read.zones.iter())
            .find(|z| z.0 == Zone::Stack)
            .and_then(|z| z.2.first())
            .filter(|o| !o.stack_ability)
            .and_then(|o| o.handles.first().cloned()))
    }

    fn on_stack_or_battlefield(&mut self, handle: &str) -> Result<bool, Refusal> {
        Ok((self.read()?.zones.iter())
            .filter(|z| matches!(z.0, Zone::Stack | Zone::Battlefield))
            .any(|z| z.2.iter().any(|o| o.handles.iter().any(|h| h == handle))))
    }

    /// Passes priority while the stack holds a trigger that will pose the
    /// payment a case is about to make (extort resolving after the cast it
    /// answers, CR 702.101a, 608.2d): only for a payment nothing else offers.
    pub(super) fn resolve_to_payment(&mut self, kind: &Payment) -> Result<(), Refusal> {
        if (self.auto_declined && *kind == Payment::Cancel) || !self.pay_none()? {
            return Ok(());
        }
        for _ in 0..PASSES {
            let r = self.read()?;
            match r.decision {
                Some((p, "priority")) if self.stack_count()? > 0 => {
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?;
                }
                _ => return Ok(()),
            }
        }
        Ok(())
    }

    /// A resolving optional payment that is first one of two colours (extort,
    /// CR 702.101a) poses that pick before the payment: the colour the case
    /// spends, else the first colour the pool holds; a declined payment takes
    /// the first (CR 118.12). `spent` is the case's `(explicit, produced)`.
    pub(super) fn pick_pay_option(
        &mut self,
        by: usize,
        kind: &Payment,
        spent: Option<(Pool, Pool)>,
    ) -> Result<(), Refusal> {
        if !self.pay_none()? || self.read()?.decision != Some((by as u8, "choose")) {
            return Ok(());
        }
        let Some(p) = self
            .pending_choice()?
            .filter(|p| p.topic == "plain" && p.choices == [0, 1])
        else {
            return Ok(());
        };
        let held = self.pool_of(by)?;
        let named = spent.map(|(e, p)| core::array::from_fn(|i| e[i] + p[i]));
        let has = |c: usize| named.map_or(held[c], |n: Pool| n[c]) > 0;
        let pick = if *kind != Payment::Cancel && !has(0) && has(2) {
            p.choices[1]
        } else {
            p.choices[0]
        };
        self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(pick))])?;
        // An option nobody can pay is dropped by the engine: the case's
        // `payment cancel` accepts that once.
        self.auto_declined = self.pay_none()?;
        Ok(())
    }

    /// An accepted payment with a symbol two colours of the pool can pay asks
    /// which (extort's `{W/B}`, CR 107.4e, 118.13b): `payment auto` takes the
    /// first half the engine lists.
    pub(super) fn pick_pay_half(&mut self, by: usize) -> Result<(), Refusal> {
        while let Some(half) = self
            .pending_choice()?
            .filter(|p| p.topic == "announce" && !p.mode)
            .and_then(|p| p.choices.first().copied())
        {
            if self.read()?.decision != Some((by as u8, "choose")) {
                break;
            }
            self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(half))])?;
        }
        Ok(())
    }

    /// Puts the activation's targets into `args`, unless it is modal, leaves a
    /// target word empty or divides an amount: its modes come before its
    /// targets (CR 602.2b) and its shares after them (CR 601.2d), so those come
    /// back to be answered after it ([`super::held`]), one entry an answer.
    pub(super) fn activation_targets(
        &mut self,
        targets: &[Target],
        groups: &[usize],
        apart: bool,
        args: &mut Vec<Arg>,
    ) -> Result<Vec<Vec<Arg>>, Refusal> {
        let targs = self.target_args(targets)?;
        if !apart && !groups.contains(&0) {
            args.extend(targs);
            return Ok(Vec::new());
        }
        let mut late: Vec<Vec<Arg>> = targs.chunks(2).map(<[Arg]>::to_vec).collect();
        let mut at = 0;
        for &n in groups {
            if n == 0 {
                late.insert(at, vec![Arg::Word("done".into())]);
            }
            at += n.max(1);
        }
        Ok(late)
    }
}

/// The seat that `a` has choose.
pub(super) fn chooser(a: &Act) -> Option<usize> {
    match a {
        Act::Choose { by, .. }
        | Act::ChooseMany { by, .. }
        | Act::ChooseOrdered { by, .. }
        | Act::ChooseNumber { by, .. }
        | Act::ChooseWord { by, .. }
        | Act::ChooseWords { by, .. }
        | Act::ChooseDivision { by, .. }
        | Act::ChooseDungeon { by, .. } => Some(*by),
        _ => None,
    }
}
