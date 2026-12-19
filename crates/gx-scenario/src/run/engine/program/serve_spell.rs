//! `gx-scenario::run::engine::program::serve_spell`: a row served as the
//! engine's [`Spell`] and [`Ability`] values, by row index and by printed
//! index (CR 601.2a, 602.1).

use super::ability::ABILITIES;
use super::row::Row;
use super::{ABILITY_ROUTINES, STATIC_ROUTINES, ScenarioProgram, TRIGGER_ROUTINES};
use gx_prog::spell::{Ability, Spell, Trigger};

/// The target-word methods of `Program` (CR 601.2c, 107.3a): the def's `up-to`, `word` and
/// `x-count` masks, for `program.rs`'s impl.
macro_rules! target_words {
    () => {
        fn up_to_targets(&self, routine: u16) -> u16 {
            self.up_to_of(routine)
        }
        fn target_counts(&self, routine: u16) -> u16 {
            self.counts_of(routine)
        }
    };
}
pub(super) use target_words;

impl ScenarioProgram {
    /// The trigger of routine `routine`: a row's own, then its granted ones.
    pub(super) fn trigger_of(&self, routine: u16) -> Option<Trigger<'_>> {
        let k = usize::from(routine.checked_sub(TRIGGER_ROUTINES)?);
        (routine < STATIC_ROUTINES)
            .then(|| {
                let (row, i) = (k / ABILITIES, k % ABILITIES);
                let own = self.rows.get(row)?.triggers.len();
                if i < own {
                    self.trigger_row(row, i)
                } else {
                    self.granted_row(row, i)
                }
            })
            .flatten()
    }

    /// The up-to target mask of spell routine `routine` (`row + 1`; CR
    /// 601.2c): the def's `up-to` words; 0 for any other routine.
    pub(super) fn up_to_of(&self, routine: u16) -> u16 {
        self.spell_of(routine).map_or(0, |r| r.up_to)
    }

    /// The target-count mask of spell routine `routine`: the def's `x-count`
    /// words (CR 107.3a); 0 for any other routine.
    pub(super) fn counts_of(&self, routine: u16) -> u16 {
        self.spell_of(routine).map_or(0, |r| r.counts)
    }

    fn spell_of(&self, routine: u16) -> Option<&Row> {
        let row = usize::from(routine).checked_sub(1)?;
        self.rows.get(row).filter(|_| routine < ABILITY_ROUTINES)
    }

    pub(super) fn spell_row(&self, row: usize) -> Option<Spell<'_>> {
        let r = self.rows.get(row).filter(|r| r.spell)?;
        Some(Spell {
            cost: r.cost,
            additional: r.additional,
            targets: &r.targets,
            timing: r.timing,
            ops: &r.ops,
            consts: &r.consts,
            regs: r.regs,
            routine: u16::try_from(row + 1).unwrap_or(u16::MAX),
            modes: r.modes,
            x: u8::from(r.x),
            divide: r.divide,
            gift: r.gift,
        })
    }

    pub(super) fn ability_row(&self, row: usize, i: usize) -> Option<Ability<'_>> {
        let a = self.rows.get(row)?.abilities.get(i)?;
        let routine = ABILITY_ROUTINES + u16::try_from(row * ABILITIES + i).ok()?;
        Some(Ability {
            cost: a.cost,
            tap: a.tap,
            mana: a.mana,
            effect: Spell {
                targets: &a.targets,
                timing: a.timing,
                ops: &a.ops,
                consts: &a.consts,
                regs: a.regs,
                routine,
                ..Spell::EMPTY
            },
            costs: &a.legs,
            zone: a.zone,
            any_player: a.any_player,
            ..Ability::default()
        })
    }
}
