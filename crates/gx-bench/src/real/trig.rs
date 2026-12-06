//! `gx-bench::real::trig`: the triggered abilities of the real-card program
//! as `Program` serves them: a row's trigger, and the intervening "if" of
//! one routine; and which activated abilities a face prints.

use super::{RealBook, TRIGGERS};
use gx_core::trigger::keyword::ENGINE_BASE;
use gx_prog::spell::{Ability, Spell, Trigger};

impl RealBook {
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
}
