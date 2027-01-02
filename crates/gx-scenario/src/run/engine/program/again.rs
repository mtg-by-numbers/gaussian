//! `gx-scenario::run::engine::program::again`: the `triggers-again` word
//! compiled for the engine (CR 603.2d); the group has no `link` or event word.

use super::{Ids, Row, TriggerWord, words};
use crate::dsl::CauseOn;
use crate::dsl::Def;
use crate::run::engine::Mutation;
use gx_prog::again::{Again, Cause};
use gx_prog::spell::{On, this};
use gx_view::ce::part::zone_bit;

/// `control::step::id` numbers.
const UPKEEP: u8 = 1;
const END: u8 = 10;

pub(super) const TRIGGERS: &[TriggerWord] = &[];

pub(super) fn link(
    _p: &mut super::ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _m: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}

/// The group's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    for w in &d.again.rows {
        let sources = words::words_filter(&w.sources, zone_bit::BATTLEFIELD, ids, mutation)?;
        let cause = match &w.cause {
            None => None,
            Some((on, f, who)) => Some(Cause {
                on: match on {
                    CauseOn::Enters => On::Enter,
                    CauseOn::Dies => On::Die,
                    CauseOn::Leaves => On::Leave,
                    CauseOn::Attacks => On::Attacks,
                    CauseOn::Draws => On::Draw,
                    CauseOn::GainsLife => On::GainLife,
                    CauseOn::LosesLife => On::LoseLife,
                    CauseOn::CombatDamage => On::Damage,
                    CauseOn::Casts => On::Cast,
                    CauseOn::TurnedFaceUp => On::TurnedFaceUp,
                    CauseOn::Upkeep => On::Step(UPKEEP),
                    CauseOn::EndStep => On::Step(END),
                },
                // Combat damage to a player is the damage row's `COMBAT` bit
                // (`gx_compile::dmgtrig::bits`), a player recipient class 0.
                seat: if *on == CauseOn::CombatDamage {
                    1 << 4
                } else {
                    *who
                },
                this: this::ANY,
                filter: words::words_filter(f, zone_bit::BATTLEFIELD, ids, mutation)?,
            }),
        };
        row.again.push(Again {
            sources,
            cause,
            when: None,
            seat: None,
            word: None,
            never: false,
            granted: false,
        });
    }
    Ok(())
}
