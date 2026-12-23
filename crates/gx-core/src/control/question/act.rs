//! A step of the judge's plan as something to do (CR 605.3a, 106.1b): the one ability it activates
//! and the mana that is to add. For the judge a source with a row for each colour is one ability;
//! for the engine each row is its own, so the row is told apart here and nowhere else.
//! Design: docs/hld/05-cast-resolve.md.

use gx_state::event::mana;

use super::Asked;
use crate::judge::{MANY, Plan, Yield};

/// A step of a plan as something to do ([`Asked::act`]).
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

impl Asked {
    /// What step `i` of `plan` activates first, for a caller that carries out a plan of this
    /// question ([`Act`]); after it, ask again. `None` when the step is no ability (a tap for
    /// convoke), or no one ability and mana was found for it: that says nothing of the payment.
    pub fn act(&self, plan: &Plan, i: usize) -> Option<Act> {
        let (q, step) = (self.question(), plan.steps().get(i)?);
        let u = q.uses.get(usize::from(step.by))?;
        let slot = *self
            .slots()
            .get(usize::from(u.obj))
            .filter(|&&s| s != u16::MAX)?;
        let add = plan.settled(&q, i)?;
        let ability = if u.tag == MANY {
            let k = usize::from(mana::ty(mana::key_of(add.words[0])));
            let rows = self.rows.get(usize::from(step.by))?;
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
