//! `until WHEN ACTION`: a one-shot exile or phase-out effect on target `r0`
//! until a specified event occurs (CR 610.3, 610.4). WHEN is `leaves` (until
//! the ability's source leaves the battlefield) or `end` (until the beginning
//! of the next end step); ACTION is `exile` or `phase`. The word belongs to
//! the last `activated` or `triggered` word, or to the spell when none came.

use super::{Def, Problem, Word};
use crate::dsl::{Cur, Owner, err};

/// What event ends the "until" one-shot effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UntilWhen {
    /// Until the creating ability's source leaves the battlefield (CR 610.3, 610.4).
    Leaves,
    /// Until the beginning of the next end step.
    End,
}

/// What the "until" one-shot effect does to target `r0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UntilAction {
    /// Exile the target, then return it under its owner's control (CR 610.3, 610.3c).
    Exile,
    /// Phase out the target, then phase it back in (CR 610.4, 610.4a).
    Phase,
}

/// One `until` word on a `def`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UntilOneShot {
    /// The routine that creates the effect.
    pub owner: Owner,
    /// The ending event.
    pub when: UntilWhen,
    /// Exile or phase out.
    pub action: UntilAction,
}

fn until(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let when = match c.word("leaves or end")? {
        "leaves" => UntilWhen::Leaves,
        "end" => UntilWhen::End,
        w => return err(line, format!("until {w:?}")),
    };
    let action = match c.word("exile or phase")? {
        "exile" => UntilAction::Exile,
        "phase" => UntilAction::Phase,
        w => return err(line, format!("until action {w:?}")),
    };
    let owner = d.last;
    d.cr2_delayed.until.push(UntilOneShot {
        owner,
        when,
        action,
    });
    Ok(())
}

/// The `until` word.
pub(super) const WORD: Word = Word {
    name: "until",
    parse: until,
    help: "until leaves|end exile|phase: exile or phase out target r0 until the event (CR 610.3, 610.4)",
};
