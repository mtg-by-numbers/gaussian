//! Settling a case's open stack and combat (docs/compliance.md#driving).

use super::Driver;
use super::drive::{PASSES, step_index};
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Act;

impl Driver<'_> {
    /// Finishes an open combat (from declare-attackers through end-of-combat)
    /// and drains remaining stack items on a final non-`hold` cast at the end
    /// of a case whose last non-directive action was a settling action without
    /// `hold`.
    pub(super) fn settle_end(&mut self) -> Result<(), Refusal> {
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
            return Ok(());
        }
        if matches!(last, Some(Act::Cast { hold: false, .. })) {
            self.resolve(0)?;
        } else if matches!(last, Some(Act::Activate { hold: false, .. }))
            && let Some(floor) = self.mana_floor.take()
        {
            self.resolve(floor)?;
        }
        let at = step_index(self.read()?.step);
        if (step_index("attackers")..=step_index("end-combat")).contains(&at) {
            self.finish_combat()?;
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
                _ => return Ok(()),
            }
        }
        Err(Refusal::unsupported(
            "drive:no-rest",
            "the combat did not end",
        ))
    }
}
