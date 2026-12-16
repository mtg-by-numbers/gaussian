//! `gx-bench::real::trig`: the triggered abilities of the real-card program
//! as `Program` serves them: a row's trigger, and the intervening "if" of
//! one routine; and which activated abilities a face prints.

use super::{ABILITIES, RealBook, TRIGGERS};
use gx_prog::spell::{Ability, Trigger};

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
    /// (`Program::trigger_zone`; CR 113.6b): 0, 2 for a graveyard, 4 for the command zone or the battlefield, 5 for the command zone alone.
    #[inline]
    pub(super) fn trigger_zone_of(&self, card: u16, i: u8) -> u8 {
        self.flat.trigger_zone(card, i)
    }

    /// The card's own printed trigger `i` (`Program::trigger`): a granted row
    /// (CR 113.10) is the engine's by routine only.
    #[inline]
    pub(super) fn trigger_printed(&self, card: u16, i: u8) -> Option<Trigger<'_>> {
        self.flat.trigger_printed(card, i)
    }

    /// The card's own printed activated ability `i` (`Program::ability`): the
    /// last `granted_abilities` rows are granted (CR 113.10a) and are the
    /// engine's by routine only.
    #[inline]
    pub(super) fn ability_printed(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        self.flat.ability_printed(card, i)
    }

    #[inline]
    pub(super) fn trigger_row(&self, card: u16, i: u8) -> Option<Trigger<'_>> {
        self.flat.trigger_row(card, i)
    }

    /// The intervening "if" of the triggered ability whose routine is
    /// `routine`: its row's `cond` (`Program::trigger_cond`).
    #[inline]
    pub(super) fn trigger_cond_of(&self, routine: u16) -> gx_prog::spell::Cond {
        self.flat.trigger_cond(routine)
    }

    /// Whether the row of `routine` shares its once-each-turn limit with the
    /// row before it (`Program::once_with_prev`; CR 603.2h).
    #[inline]
    pub(super) fn once_with_prev_of(&self, routine: u16) -> bool {
        self.flat.once_with_prev(routine)
    }

    /// The members of that row's compound `cond`
    /// (`Program::trigger_cond_members`; CR 603.4).
    #[inline]
    pub(super) fn trigger_members_of(&self, routine: u16) -> [gx_prog::spell::Cond; 2] {
        self.flat.trigger_members(routine)
    }
}
