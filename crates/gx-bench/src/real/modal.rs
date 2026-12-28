//! `gx-bench::real::modal`: the real-card program's modal spells' and
//! triggers' target offsets and spell pick counts (CR 700.2, 700.2a, 700.2d,
//! 702.120a, 601.2c, 603.3c) as `Program::mode_targets` and
//! `Program::mode_pick` of [`super::RealBook`] read them.
//!
//! One list per card, from its row's `mode_targets` (and per trigger from
//! `TriggerRow::mode_targets`): the first target index of each mode, then one
//! past the last. A spell or trigger that is not modal has an empty list.
//! `picks` holds each card's spell `ModePick` (a trigger's stands beside its offsets) (`ModePick::ONE` when it is not
//! a multi-mode or surcharge spell).
//!
//! Cost: built once with the program; a read is one vector index, made
//! only for a modal spell's or trigger's mode and target stages.

use super::{ABILITIES, statics, trigger_split};
use gx_compile::layout::Row;
use gx_prog::spell::mode_history::NONE;
use gx_prog::spell::{ModePick, ModeWhen};

/// A trigger's mode offsets, its pick and the counts a condition brings.
type TriggerModes = (Vec<u8>, ModePick, Option<ModeWhen>);

/// The target offsets and pick counts of every card's modal spells and
/// triggers, by card id - 1 (a spell's routine id is its card id; a trigger's
/// routine id is `trigger_routine(card, i)`).
pub struct Modes {
    by_card: Vec<Vec<u8>>,
    picks: Vec<ModePick>,
    /// Each card's spell's `Row::mode_when`.
    when: Vec<Option<ModeWhen>>,
    /// Each card's spell's `Program::mode_chooser` code (CR 700.2e).
    chooser: Vec<u8>,
    extra: Vec<(Vec<u8>, Vec<gx_prog::spell::Pips>, u32)>,
    costs: bool,
    by_trigger: Vec<Vec<TriggerModes>>,
    /// Each card's activated abilities' offsets and `AbilityRow::mode_history` (CR 602.2b, 700.2c).
    by_ability: Vec<Vec<(Vec<u8>, u8)>>,
    /// Each card's triggers' `TriggerRow::mode_history`.
    history: Vec<Vec<u8>>,
}

impl Modes {
    /// The offsets and pick counts of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        Self {
            by_card: rows.iter().map(|r| r.mode_targets.clone()).collect(),
            picks: rows.iter().map(|r| r.mode_pick).collect(),
            when: rows.iter().map(|r| r.mode_when).collect(),
            chooser: rows.iter().map(|r| r.mode_chooser).collect(),
            extra: rows.iter().map(|r| r.mode_extra.clone()).collect(),
            costs: rows.iter().any(|r| !r.mode_extra.1.is_empty()),
            by_trigger: rows
                .iter()
                .map(|r| {
                    let of = |t: &gx_compile::layout::TriggerRow| {
                        (t.mode_targets.clone(), t.mode_pick, t.mode_when)
                    };
                    r.triggers.iter().map(of).collect()
                })
                .collect(),
            by_ability: rows
                .iter()
                .map(|r| {
                    let of = |a: &gx_compile::layout::AbilityRow| {
                        (a.mode_targets.clone(), a.mode_history)
                    };
                    r.abilities.iter().map(of).collect()
                })
                .collect(),
            history: rows
                .iter()
                .map(|r| r.triggers.iter().map(|t| t.mode_history).collect())
                .collect(),
        }
    }

    /// The offsets of the spell or trigger whose routine is `routine`
    /// (`Program::mode_targets`).
    pub fn of_routine(&self, routine: u16) -> &[u8] {
        if let Some(t) = trigger_split(routine) {
            return self.trigger(t).map_or(&[], |t| &t.0);
        }
        if let Some(k) = routine.checked_sub(ABILITIES) {
            return self.ability(k).map_or(&[], |a| &a.0);
        }
        (routine < statics::BASE)
            .then(|| {
                usize::from(routine)
                    .checked_sub(1)
                    .and_then(|k| self.by_card.get(k))
            })
            .flatten()
            .map_or(&[], Vec::as_slice)
    }

    /// The offsets and mode memory of the activated ability at `k` past [`ABILITIES`].
    fn ability(&self, k: u16) -> Option<&(Vec<u8>, u8)> {
        let c = usize::from(k / 8).checked_sub(1)?;
        self.by_ability.get(c)?.get(usize::from(k % 8))
    }

    /// The offsets and pick of trigger `i` of card `c`.
    fn trigger(&self, (c, i): (u16, u8)) -> Option<&TriggerModes> {
        let c = usize::from(c).checked_sub(1)?;
        self.by_trigger.get(c)?.get(usize::from(i))
    }

    /// How many modes the spell or trigger whose routine is `routine` chooses and a
    /// spell's per-extra-mode surcharge (`Program::mode_pick`).
    pub fn pick_of_routine(&self, routine: u16) -> ModePick {
        if let Some(t) = trigger_split(routine) {
            return self.trigger(t).map_or(ModePick::ONE, |t| t.1);
        }
        (routine < statics::BASE)
            .then(|| {
                usize::from(routine)
                    .checked_sub(1)
                    .and_then(|k| self.picks.get(k))
                    .copied()
            })
            .flatten()
            .unwrap_or(ModePick::ONE)
    }

    /// The counts of the spell or trigger whose routine is `routine` that a condition
    /// brings (`Program::mode_when`).
    pub fn when_of_routine(&self, routine: u16) -> Option<&ModeWhen> {
        if let Some(t) = trigger_split(routine) {
            return self.trigger(t)?.2.as_ref();
        }
        if routine >= statics::BASE {
            return None;
        }
        self.when
            .get(usize::from(routine).checked_sub(1)?)?
            .as_ref()
    }

    /// Who chooses the modes of the spell whose routine is `routine`
    /// (`Program::mode_chooser`); the controller for any other id.
    pub fn chooser_of_routine(&self, routine: u16) -> u8 {
        if routine >= statics::BASE {
            return gx_prog::spell::mode_chooser::CONTROLLER;
        }
        usize::from(routine)
            .checked_sub(1)
            .and_then(|k| self.chooser.get(k))
            .copied()
            .unwrap_or(gx_prog::spell::mode_chooser::CONTROLLER)
    }

    pub fn any_costs(&self) -> bool {
        self.costs
    }

    /// The weights, own costs and repeat marks of the spell whose routine is
    /// `routine` (`Program::mode_weights`, `mode_costs`, `mode_same`).
    pub fn extra_of_routine(
        &self,
        routine: u16,
    ) -> Option<&(Vec<u8>, Vec<gx_prog::spell::Pips>, u32)> {
        (routine < statics::BASE)
            .then(|| {
                usize::from(routine)
                    .checked_sub(1)
                    .and_then(|k| self.extra.get(k))
            })
            .flatten()
    }

    /// How long the trigger whose routine is `routine` remembers its chosen
    /// modes (`Program::mode_history`); `NONE` for a spell or another id.
    pub fn history_of_routine(&self, routine: u16) -> u8 {
        if let Some(k) = routine
            .checked_sub(ABILITIES)
            .filter(|_| trigger_split(routine).is_none())
        {
            return self.ability(k).map_or(NONE, |a| a.1);
        }
        trigger_split(routine)
            .and_then(|(c, i)| {
                let c = usize::from(c).checked_sub(1)?;
                self.history.get(c)?.get(usize::from(i)).copied()
            })
            .unwrap_or(NONE)
    }
}

/// `Program`'s mode facts (weights, own costs, repeat marks) from the
/// [`Modes`] of [`super::RealBook`], for its impl.
macro_rules! mode_methods {
    ($s:ident) => {
        fn has_mode_costs(&$s) -> bool {
            $s.modes.any_costs()
        }
        fn mode_when(&$s, r: u16) -> Option<&gx_prog::spell::ModeWhen> {
            $s.modes.when_of_routine(r)
        }
        fn mode_chooser(&$s, r: u16) -> u8 {
            $s.modes.chooser_of_routine(r)
        }
        fn mode_weights(&$s, r: u16) -> &[u8] {
            $s.modes.extra_of_routine(r).map_or(&[], |e| &e.0)
        }
        fn mode_costs(&$s, r: u16) -> &[gx_prog::spell::Pips] {
            $s.modes.extra_of_routine(r).map_or(&[], |e| &e.1)
        }
        fn mode_same(&$s, r: u16) -> u32 {
            $s.modes.extra_of_routine(r).map_or(0, |e| e.2)
        }
    };
}
pub(crate) use mode_methods;
