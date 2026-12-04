//! `gx-scenario::run::engine::program::serve`: the rows' triggered abilities
//! served as the engine's [`Trigger`] values: a face's own printed ones by
//! index, and the ones it grants another object by routine only (CR 113.10,
//! 613.1f, 603.3a).

use super::super::mutant::Mutation;
use super::ScenarioProgram;
use super::ability::{ABILITIES, TRIGGER_ROUTINES, TriggerRow};
use gx_prog::spell::{Spell, Trigger, this};

impl ScenarioProgram {
    /// Triggered ability `i` of `row`: its own, for the printed list.
    pub(super) fn trigger_row(&self, row: usize, i: usize) -> Option<Trigger<'_>> {
        let t = self.rows.get(row)?.triggers.get(i)?;
        self.trigger_at(row, i, t)
    }

    /// The granted trigger at index `i` of `row`, after its own: served only
    /// by routine, never by [`Trigger::card`](gx_view::ce::part::Program::trigger)
    /// (CR 113.10, 613.1f).
    pub(super) fn granted_row(&self, row: usize, i: usize) -> Option<Trigger<'_>> {
        let r = self.rows.get(row)?;
        let t = r.granted.get(i.checked_sub(r.triggers.len())?)?;
        self.trigger_at(row, i, t)
    }

    fn trigger_at<'a>(&'a self, row: usize, i: usize, t: &'a TriggerRow) -> Option<Trigger<'a>> {
        let routine = TRIGGER_ROUTINES + u16::try_from(row * ABILITIES + i).ok()?;
        // CR 106.12a, 603.2: the wrong engine hears a tap with the first
        // "tapped for mana" row only.
        if self.mutation == Mutation::ForManaFirstRowOnly
            && t.this & this::FOR_MANA != 0
            && self.rows.get(..row).is_some_and(|rs| {
                rs.iter()
                    .any(|r| r.triggers.iter().any(|x| x.this & this::FOR_MANA != 0))
            })
        {
            return None;
        }
        Some(Trigger {
            on: t.on,
            seat: t.seat,
            this: t.this,
            filter: t.filter,
            effect: Spell {
                ops: &t.ops,
                targets: &t.targets,
                consts: &t.consts,
                regs: t.regs,
                routine,
                ..Spell::EMPTY
            },
        })
    }
}
