//! `gx-bench::real::modal`: the real-card program's modal spells' and
//! triggers' target offsets and spell pick counts (CR 700.2, 700.2a, 700.2d,
//! 702.120a, 601.2c, 603.3c) as `Program::mode_targets` and
//! `Program::mode_pick` of [`super::RealBook`] read them.
//!
//! One list per card, from its row's `mode_targets` (and per trigger from
//! `TriggerRow::mode_targets`): the first target index of each mode, then one
//! past the last. A spell or trigger that is not modal has an empty list.
//! `picks` holds each card's spell `ModePick` (`ModePick::ONE` when it is not
//! a multi-mode or surcharge spell).
//!
//! Cost: built once with the program; a read is one vector index, made
//! only for a modal spell's or trigger's mode and target stages.

use super::{TRIGGERS, statics};
use gx_compile::layout::Row;
use gx_prog::spell::ModePick;

/// The target offsets and pick counts of every card's modal spells and
/// triggers, by card id - 1 (a spell's routine id is its card id; a trigger's
/// routine id is `TRIGGERS + card * 8 + i`).
pub struct Modes {
    by_card: Vec<Vec<u8>>,
    picks: Vec<ModePick>,
    by_trigger: Vec<Vec<Vec<u8>>>,
    /// Each card's triggers' `TriggerRow::mode_history`.
    history: Vec<Vec<u8>>,
}

impl Modes {
    /// The offsets and pick counts of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        Self {
            by_card: rows.iter().map(|r| r.mode_targets.clone()).collect(),
            picks: rows.iter().map(|r| r.mode_pick).collect(),
            by_trigger: rows
                .iter()
                .map(|r| r.triggers.iter().map(|t| t.mode_targets.clone()).collect())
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
        if let Some(k) = routine.checked_sub(TRIGGERS) {
            return usize::from(k / 8)
                .checked_sub(1)
                .and_then(|c| self.by_trigger.get(c)?.get(usize::from(k % 8)))
                .map_or(&[], Vec::as_slice);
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

    /// How many modes the spell whose routine is `routine` chooses and its
    /// per-extra-mode surcharge (`Program::mode_pick`).
    pub fn pick_of_routine(&self, routine: u16) -> ModePick {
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

    /// How long the trigger whose routine is `routine` remembers its chosen
    /// modes (`Program::mode_history`); `NONE` for a spell or another id.
    pub fn history_of_routine(&self, routine: u16) -> u8 {
        routine
            .checked_sub(TRIGGERS)
            .and_then(|k| {
                let c = usize::from(k / 8).checked_sub(1)?;
                self.history.get(c)?.get(usize::from(k % 8)).copied()
            })
            .unwrap_or(gx_prog::spell::mode_history::NONE)
    }
}
