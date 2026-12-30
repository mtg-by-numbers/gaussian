//! Settling a case's open stack and combat (docs/compliance.md#driving).

use super::Driver;
use super::drive::{PASSES, step_index};
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList};

impl Driver<'_> {
    /// Finishes an open combat (from declare-attackers through end-of-combat)
    /// and drains remaining stack items on a final non-`hold` cast at the end
    /// of a case whose last non-directive action was a settling action without
    /// `hold`.
    pub(super) fn settle_end(&mut self) -> Result<(), Refusal> {
        self.answer_moot_colours()?;
        // What the case leaves open at its end because only one answer is possible.
        let at = core::mem::replace(&mut self.at, self.case.actions.len());
        let sole = self.answer_sole(&Act::Pass(0));
        self.at = at;
        sole?;
        let last = self
            .case
            .actions
            .iter()
            .rev()
            .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        let settling = matches!(
            last,
            Some(
                Act::Block { hold: false, .. }
                    | Act::Assign { hold: false, .. }
                    | Act::Cast { hold: false, .. }
                    | Act::Activate { hold: false, .. }
                    | Act::Attack { hold: false, .. }
            )
        );
        if !settling {
            return self.settle_announced();
        }
        self.answer_unscripted()?;
        if matches!(last, Some(Act::Cast { hold: false, .. })) {
            self.resolve(None, 0)?;
        } else if matches!(last, Some(Act::Activate { hold: false, .. }))
            && let Some(floor) = self.mana_floor.take()
        {
            let kept = self.keeps_the_stack()?;
            self.resolve(None, if kept { floor } else { 0 })?;
            // The mana it made is what the case looks at: the step stays (CR 500.5).
            return Ok(());
        }
        let at = step_index(self.read()?.step);
        if (step_index("attackers")..=step_index("end-combat")).contains(&at) {
            self.finish_combat()?;
        }
        Ok(())
    }

    /// Whether what waits under a last mana ability is the case's to keep: it
    /// holds something or pays by hand, or a spell waits. Else only abilities
    /// wait that nobody held, and they resolve by the end.
    fn keeps_the_stack(&mut self) -> Result<bool, Refusal> {
        let asks = self.case.actions.iter().any(|a| {
            matches!(
                a,
                Act::Payment { .. }
                    | Act::Cast { hold: true, .. }
                    | Act::Activate { hold: true, .. }
                    | Act::Attack { hold: true, .. }
                    | Act::Block { hold: true, .. }
                    | Act::Assign { hold: true, .. }
            )
        });
        let spell = self
            .read()?
            .zones
            .iter()
            .any(|z| z.0 == crate::dsl::Zone::Stack && z.2.iter().any(|o| !o.stack_ability));
        Ok(asks || spell)
    }

    /// Notes whether `a`, not an answer, left a target to another seat to name.
    pub(super) fn note_asked(&mut self, a: &Act) -> Result<(), Refusal> {
        if super::sole::answers(a) || matches!(a, Act::Checkpoint | Act::AssertReplay) {
            return Ok(());
        }
        self.asked_other = false;
        if let Act::Cast {
            by, hold: false, ..
        }
        | Act::Activate {
            by, hold: false, ..
        } = a
            && self.pending_choice()?.is_some_and(|p| p.topic == "target")
            // A target asked after something resolved is a trigger's, not this announcement's.
            && self.eng.auto_choice_log().map_or(0, |(_, r)| r) == self.auto_choice.offers.resolved
        {
            let asked = self.read()?.decision;
            self.asked_other = asked.is_some_and(|d| usize::from(d.0) != *by);
        }
        Ok(())
    }

    /// A case that ends on the answers to a choice made as a spell or
    /// ability was put on the stack (an opponent names a target, CR 602.2b,
    /// 115.1) has had nobody pass since: without `hold` it still resolves.
    fn settle_announced(&mut self) -> Result<(), Refusal> {
        if self.asked_other
            && self.mana_floor.is_none()
            && self.at_priority()?
            && self.stack_count()? > 0
        {
            self.resolve(None, 0)?;
        }
        Ok(())
    }

    /// A cast or non-mana activation without `hold`, made in combat (declare
    /// attackers up to end of combat) and back to an empty stack, runs the
    /// combat to its end, as an attack or a block without `hold` does
    /// (docs/compliance.md, Driving): the spell resolved first, so a trick
    /// lands before combat damage and its effect meets the rest of combat.
    /// In declare attackers, a later `block` or `assign` of the case keeps
    /// the combat open for it. `at` is the index of the action just made.
    pub(super) fn settle_combat_after_cast(&mut self, at: usize) -> Result<(), Refusal> {
        if self.pay.is_some() || self.stack_count()? > 0 {
            return Ok(());
        }
        let step = step_index(self.read()?.step);
        let first = if step == step_index("attackers") {
            let later = self.case.actions.get(at + 1..).unwrap_or(&[]);
            if later
                .iter()
                .any(|a| matches!(a, Act::Block { .. } | Act::Assign { .. }))
            {
                return Ok(());
            }
            step_index("attackers")
        } else {
            step_index("blockers")
        };
        if (first..step_index("end-combat")).contains(&step) {
            self.finish_combat()?;
        }
        Ok(())
    }

    /// Runs the combat past its end-of-combat step into the postcombat main phase.
    pub(super) fn finish_combat(&mut self) -> Result<(), Refusal> {
        let end = step_index("end-combat");
        for _ in 0..PASSES {
            let r = self.read()?;
            let at = step_index(r.step);
            let in_combat = (step_index("begin-combat")..=end).contains(&at);
            match r.decision {
                Some((p, "blockers")) => {
                    self.apply(usize::from(p), Verb::Block, vec![Arg::Word("done".into())])?;
                    self.blockers_declared = true;
                }
                Some((p, "priority")) if in_combat => {
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?
                }
                // Waiting triggers of one controller and one ability (myriad's
                // exile of each copy, CR 702.116a) are placed in any order: the
                // case names none, so they go in their row order (CR 603.3b). A
                // case whose next action is a choice orders them itself.
                Some((p, "trigger-order"))
                    if in_combat && r.pending_alike && !self.choice_follows() =>
                {
                    let n = i64::try_from(r.pending_triggers).unwrap_or(0);
                    let mut args = vec![Arg::Word("ordered-ordinals".into())];
                    args.extend((1..=n).map(Arg::Int));
                    self.apply(usize::from(p), Verb::Choose, args)?;
                }
                _ => return Ok(()),
            }
        }
        Err(Refusal::unsupported(
            "drive:no-rest",
            "the combat did not end",
        ))
    }

    /// Whether the fixture action after the one being driven is a choice: it
    /// answers what the engine asks next, so the reader leaves the question
    /// to it.
    fn choice_follows(&self) -> bool {
        let next = self
            .case
            .actions
            .get(self.at + 1..)
            .unwrap_or(&[])
            .iter()
            .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        matches!(
            next,
            Some(Act::Choose { .. } | Act::ChooseMany { .. } | Act::ChooseOrdered { .. })
        )
    }

    /// Whether the next fixture action is a choice of `by`'s own.
    pub(super) fn next_chooses(&self, by: usize) -> bool {
        let later = self.case.actions.get(self.at + 1..).unwrap_or(&[]);
        let next = later
            .iter()
            .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        matches!(
            next,
            Some(Act::Choose { by: p, .. } | Act::ChooseMany { by: p, .. }
                | Act::ChooseOrdered { by: p, .. } | Act::ChooseNumber { by: p, .. }
                | Act::ChooseWord { by: p, .. } | Act::ChooseWords { by: p, .. })
                if *p == by
        )
    }

    /// Whether the next non-directive fixture action after `at` explicitly names
    /// the card(s) just auto-discarded since `log_before` (CR 101.3, 702.35a),
    /// so [`Driver::resolve`] stops before auto-resolving any trigger it stacked.
    pub(super) fn forced_discard_choose_follows(
        &mut self,
        at: Option<usize>,
        before: usize,
        log_before: u64,
    ) -> Result<bool, Refusal> {
        let Some(at) = at else {
            return Ok(false);
        };
        if self.pending_choice()?.is_some() || !self.at_priority()? || self.stack_count()? <= before
        {
            return Ok(false);
        }
        let next = self
            .case
            .actions
            .get(at + 1..)
            .unwrap_or(&[])
            .iter()
            .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        let (by, named) = match next {
            Some(Act::Choose { by, value, .. }) => (*by, std::slice::from_ref(value)),
            Some(Act::ChooseMany {
                by,
                picks: PickList::Targets(ts),
            }) if !ts.is_empty() => (*by, ts.as_slice()),
            _ => return Ok(false),
        };
        self.eng.rebind_handles();
        let Some(mut want) = self.target_slots(named) else {
            return Ok(false);
        };
        want.sort_unstable();
        let read = self.read()?;
        Ok(self
            .matching_forced_discard_batch(by, &read, &want, log_before)
            .is_some())
    }

    /// Whether the case's next action answers a choice the stack has yet to
    /// pose: a `choose` of any form (object, word, number, division) at a priority decision with objects on the stack and
    /// no decision open (a trigger that asks when it resolves, CR 608.2d), so
    /// the stack settles one object at a time until the choice is open.
    pub(super) fn choice_awaited(
        &mut self,
        at: Option<usize>,
        stack: usize,
    ) -> Result<bool, Refusal> {
        let Some(at) = at.filter(|_| stack > 0) else {
            return Ok(false);
        };
        let next = self
            .case
            .actions
            .get(at + 1..)
            .unwrap_or(&[])
            .iter()
            .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        let (by, named) = match next {
            Some(Act::Choose { by, value, .. }) => (*by, std::slice::from_ref(value)),
            Some(Act::ChooseMany {
                by,
                picks: PickList::Targets(ts),
            }) => (*by, ts.as_slice()),
            // A word, a number or a division names nothing already settled
            // (CR 117.4, 608.2d).
            Some(
                Act::ChooseWord { .. }
                | Act::ChooseWords { .. }
                | Act::ChooseDivision { .. }
                | Act::ChooseDungeon { .. },
            ) => {
                return Ok(self.pending_choice()?.is_none() && self.at_priority()?);
            }
            // A number may name the regeneration shield the engine already
            // used ([`Driver::regen_shield_number`]).
            Some(Act::ChooseNumber { .. }) => {
                return Ok(self.pending_choice()?.is_none()
                    && self.at_priority()?
                    && !self.shield_used_since_snapshot());
            }
            _ => return Ok(false),
        };
        if self.pending_choice()?.is_some() || !self.at_priority()? {
            return Ok(false);
        }
        // A choose that names what the engine already settled stays for
        // [`Driver::already_auto_chosen`].
        self.eng.rebind_handles();
        let Some(mut want) = self.target_slots(named) else {
            return Ok(true);
        };
        want.sort_unstable();
        let read = self.read()?;
        let log = self.auto_choice.log_tail();
        Ok(self
            .matching_forced_discard_batch(by, &read, &want, log)
            .is_none())
    }

    /// Whether `a` can already be made at the present `Priority` decision
    /// without settling the stack (a legal response).
    fn action_legal_now(&mut self, a: &Act) -> bool {
        use crate::run::engine::ActionProbe;
        self.eng.rebind_handles();
        let (by, h, probe) = match a {
            Act::Cast {
                by,
                card,
                modes,
                back,
                ..
            } => {
                let Some((h, (face, mode))) = self.cast_face_mode(*by, card, (modes, *back)) else {
                    return false;
                };
                let complete = !self.case.mana.iter().any(|(p, _)| p == by);
                (*by, h, ActionProbe::Cast(face, mode, complete))
            }
            Act::Activate {
                by,
                source,
                ability,
                granted,
                producing,
                ..
            } => {
                let Some(h) = self.handles.get(source.as_str()).cloned() else {
                    return false;
                };
                let probe = if granted.is_none()
                    && let Some(i) = (*ability as usize).checked_sub(1)
                    && let Some(sp) = self.eng.printed_special(&h, i)
                {
                    ActionProbe::Special(sp)
                } else if let Ok(index) =
                    self.printed((source, granted.as_deref()), *ability, producing.as_deref())
                {
                    ActionProbe::Activate(index)
                } else {
                    return false;
                };
                (*by, h, probe)
            }
            _ => return false,
        };
        matches!(
            self.eng.action_legal_now(by as u8, &h, probe),
            Some(Ok(true))
        )
    }

    /// Whether the stack should settle before the next non-directive action
    /// after `at`. `on_end_or_pass` is true when draining held items after a
    /// non-`hold` cast or activation, and false when resuming after a choice.
    pub(super) fn should_settle_before_next(&mut self, at: usize, on_end_or_pass: bool) -> bool {
        let next = self
            .case
            .actions
            .get(at + 1..)
            .unwrap_or(&[])
            .iter()
            .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay))
            .cloned();
        match next {
            None | Some(Act::Pass(_)) => on_end_or_pass,
            Some(
                Act::Play { .. } | Act::Attack { .. } | Act::Block { .. } | Act::Assign { .. },
            ) => true,
            Some(ref a @ (Act::Cast { .. } | Act::Activate { .. })) => !self.action_legal_now(a),
            Some(_) => false,
        }
    }
}
