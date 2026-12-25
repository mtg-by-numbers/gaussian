//! A step of the judge's plan as something to do (CR 605.3a, 106.1b): the one ability it activates
//! and the mana that is to add. For the judge a source with a row for each colour is one ability;
//! for the engine each row is its own, so the row is told apart here and nowhere else.
//! Design: docs/hld/05-cast-resolve.md.

use gx_state::event::mana;

use super::{Asked, Change};
use crate::judge::{MANY, Plan, Step, TAKES, Use, Yield};

/// A step of a plan as something to do ([`Way::act`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Act {
    /// The permanent, and the one ability of it to activate.
    pub slot: u16,
    pub ability: u8,
    /// How often the step activates it. With more than one, the next may have to add another type.
    pub times: u8,
    /// The mana this activation is to add, with the type of every unit the player picks.
    pub add: Yield,
}

/// A yes with its plan, bound to the question it answers: a plan read against another total or pool
/// would name other mana.
#[derive(Clone, Copy, Debug)]
pub struct Way<'a> {
    asked: &'a Asked,
    change: Change<'a>,
    plan: Plan,
}

impl<'a> Way<'a> {
    /// `plan` pays `asked` after `change`: without what it does not need.
    pub(super) fn new(asked: &'a Asked, change: &Change<'a>, mut plan: Plan) -> Option<Self> {
        let own = asked.own_in(&plan);
        plan.thin(&asked.changed(&asked.paid_by(change, &own))?);
        let change = *change;
        Some(Self {
            asked,
            change,
            plan,
        })
    }

    /// The plan: its steps, and what each takes by the bits of [`Asked::slots`].
    pub const fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Whether the plan pays the mana cost of a mana ability that nothing but mana limits, so that
    /// activations of it could go round for ever; with `each`, of any mana ability.
    pub(in crate::control) fn circles(&self, each: bool) -> bool {
        let uses = self.asked.facts().uses;
        let round = |s: &Step| {
            let u = uses.get(usize::from(s.by));
            u.is_some_and(|u| u.fee != 0 && (each || !u.uses_up()))
        };
        self.plan.steps().iter().any(round)
    }

    /// What step `i` activates first, for a caller that carries the plan out; after it, ask
    /// again. `None` when the step is no ability (a tap for
    /// convoke), or no one ability and mana was found for it: that says nothing of the payment.
    pub fn act(&self, i: usize) -> Option<Act> {
        let (a, plan) = (self.asked, &self.plan);
        let own = a.own_in(plan);
        let c = a.paid_by(&self.change, &own);
        let (q, step) = (a.changed(&c)?, plan.steps().get(i)?);
        let u = q.uses.get(usize::from(step.by))?;
        let slot = *a
            .slots()
            .get(usize::from(u.obj))
            .filter(|&&s| s != u16::MAX)?;
        let add = plan.settled(&q, i)?;
        let ability = if u.tag == MANY {
            let k = usize::from(mana::ty(mana::key_of(add.words[0])));
            let rows = a.rows.get(usize::from(step.by))?;
            *rows.get(k).filter(|&&r| r != MANY)?
        } else {
            u.tag
        };
        Some(Act {
            slot,
            ability,
            times: step.times,
            add,
        })
    }

    /// Whether the plan can be carried out with ability `ability` of the permanent in `slot` before
    /// all else: it has it as a step whose cost takes nothing but its own source, and no step before
    /// that one uses the source or, as `frees` says, could need what ends when it leaves (CR 601.2g,
    /// 605.3a, 611.3b). The amounts are read without what a cost gives up, and no ability with a
    /// condition is in such a plan (`activate::question::leaving`, `holds`).
    pub(in crate::control) fn can_begin(
        &self,
        (slot, ability): (u16, u8),
        frees: impl FnOnce() -> bool,
    ) -> bool {
        let (q, steps) = (self.asked.facts(), self.plan.steps());
        let uses = |s: &Step| -> Option<&Use> { q.uses.get(usize::from(s.by)) };
        let named = |k: &usize| {
            self.act(*k)
                .is_some_and(|a| (a.slot, a.ability) == (slot, ability))
        };
        let Some(k) = (0..steps.len()).find(named) else {
            return false;
        };
        if k == 0 {
            return true;
        }
        let Some((s, u)) = steps.get(k).and_then(|s| Some((s, uses(s)?))) else {
            return false;
        };
        let me = 1u32 << (u.obj & 31);
        let alone = s.times == 1 && (u.fee, u.life, u.hurts) == (0, 0, 0);
        // Engine point (wrong): only the plan's first step is one to begin with.
        !gx_state::mutant::on("pay-window-begins-with-the-first-step")
            && alone
            && s.took == [0; TAKES]
            && steps.iter().take(k).all(|b| {
                b.took.iter().all(|t| t & me == 0) && uses(b).is_some_and(|x| x.obj != u.obj)
            })
            && !frees()
    }
}
