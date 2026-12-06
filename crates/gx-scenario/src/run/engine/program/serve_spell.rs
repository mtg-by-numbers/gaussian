//! `gx-scenario::run::engine::program::serve_spell`: a row served as the
//! engine's [`Spell`] and [`Ability`] values, by row index and by printed
//! index (CR 601.2a, 602.1).

use super::ability::ABILITIES;
use super::{ABILITY_ROUTINES, ScenarioProgram};
use gx_prog::spell::{Ability, Spell};

impl ScenarioProgram {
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
            x: r.x,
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
