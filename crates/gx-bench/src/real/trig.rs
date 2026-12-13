//! `gx-bench::real::trig`: the triggered abilities of the real-card program
//! as `Program` serves them: a row's trigger, and the intervening "if" of
//! one routine; and which activated abilities a face prints.

use super::{ABILITIES, RealBook, TRIGGERS};
use gx_core::trigger::keyword::ENGINE_BASE;
use gx_prog::spell::{Ability, Spell, Trigger};

/// The card id and ability index of printed activated-ability routine
/// `routine`, or `None` for another routine (`Program::ability_by_routine`).
pub(super) fn printed_ability(routine: u16) -> Option<(u16, u8)> {
    let k = (routine < TRIGGERS)
        .then(|| routine.checked_sub(ABILITIES))
        .flatten()?;
    Some((k / 8, (k % 8) as u8))
}

impl RealBook {
    /// The zone printed trigger `i` of card row `card` works from
    /// (`Program::trigger_zone`; CR 113.6b): 0, 2 for a graveyard, 4 for the command zone or the battlefield.
    pub(super) fn trigger_zone_of(&self, card: u16, i: u8) -> u8 {
        self.row(card)
            .and_then(|r| r.triggers.get(usize::from(i)))
            .map_or(0, |t| t.zone)
    }

    /// The card's own printed trigger `i` (`Program::trigger`): a granted row
    /// (CR 113.10) is the engine's by routine only.
    pub(super) fn trigger_printed(&self, card: u16, i: u8) -> Option<Trigger<'_>> {
        (i < self.row(card)?.own_triggers).then(|| self.trigger_row(card, i))?
    }

    /// The card's own printed activated ability `i` (`Program::ability`): the
    /// last `granted_abilities` rows are granted (CR 113.10a) and are the
    /// engine's by routine only.
    pub(super) fn ability_printed(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = self.row(card)?;
        let own = r.abilities.len() - usize::from(r.granted_abilities);
        (usize::from(i) < own).then(|| self.ability_row(card, i))?
    }

    pub(super) fn trigger_row(&self, card: u16, i: u8) -> Option<Trigger<'_>> {
        let t = self.row(card)?.triggers.get(usize::from(i))?;
        let consts = self
            .trigger_words
            .get(usize::from(card).checked_sub(1)?)?
            .get(usize::from(i))?;
        let routine = card
            .checked_mul(8)
            .and_then(|k| k.checked_add(TRIGGERS + u16::from(i)))
            .filter(|&r| r < ENGINE_BASE)?;
        Some(Trigger {
            on: t.on,
            seat: t.seat,
            this: t.this,
            filter: t.filter,
            effect: Spell {
                ops: &t.ops,
                consts,
                regs: t.regs,
                targets: &t.targets,
                routine,
                modes: t.modes,
                ..Spell::EMPTY
            },
        })
    }

    /// The intervening "if" of the triggered ability whose routine is
    /// `routine`: its row's `cond` (`Program::trigger_cond`).
    pub(super) fn trigger_cond_of(&self, routine: u16) -> gx_prog::spell::Cond {
        routine
            .checked_sub(TRIGGERS)
            .and_then(|k| self.row(k / 8)?.triggers.get(usize::from(k % 8)))
            .map_or(gx_prog::spell::Cond::NONE, |t| t.cond)
    }

    /// Whether the row of `routine` shares its once-each-turn limit with the
    /// row before it (`Program::once_with_prev`; CR 603.2h).
    pub(super) fn once_with_prev_of(&self, routine: u16) -> bool {
        routine
            .checked_sub(TRIGGERS)
            .and_then(|k| self.row(k / 8)?.triggers.get(usize::from(k % 8)))
            .is_some_and(|t| t.once_with_prev)
    }

    /// The members of that row's compound `cond`
    /// (`Program::trigger_cond_members`; CR 603.4).
    pub(super) fn trigger_members_of(&self, routine: u16) -> [gx_prog::spell::Cond; 2] {
        routine
            .checked_sub(TRIGGERS)
            .and_then(|k| self.row(k / 8)?.triggers.get(usize::from(k % 8)))
            .map_or([gx_prog::spell::Cond::NONE; 2], |t| t.members)
    }
}
