//! A step of the judge's plan as something to do (CR 605.3a, 106.1b): the one ability it activates
//! and the mana that is to add. For the judge a source with a row for each colour is one ability;
//! for the engine each row is its own, so the row is told apart here and nowhere else.
//! Design: docs/hld/05-cast-resolve.md.

use gx_state::event::mana;

use super::{Asked, Change};
use crate::judge::{MANY, Plan, Yield};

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
        plan.thin(&asked.changed(change)?);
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

    /// What step `i` activates first, for a caller that carries the plan out; after it, ask
    /// again. `None` when the step is no ability (a tap for
    /// convoke), or no one ability and mana was found for it: that says nothing of the payment.
    pub fn act(&self, i: usize) -> Option<Act> {
        let (a, plan) = (self.asked, &self.plan);
        let (q, step) = (a.changed(&self.change)?, plan.steps().get(i)?);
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
}
