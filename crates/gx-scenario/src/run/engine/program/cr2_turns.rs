//! `gx-scenario::run::engine::program::cr2_turns`: the `turns` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_turns::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use gx_prog::spell::{On, seat};

/// The `turns` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[
    TriggerWord {
        name: "begin-combat",
        on: |_| (On::Step(BEGIN_COMBAT), seat::YOU),
    },
    TriggerWord {
        name: "end-combat",
        on: |m| {
            // CR 511.2: broken, it triggers as the second main phase begins.
            let at = if m == Mutation::EndCombatTriggerLate {
                MAIN2
            } else {
                END_COMBAT
            };
            (On::Step(at), seat::YOU)
        },
    },
    TriggerWord {
        name: "end-step",
        on: |m| {
            // CR 513.1: broken, it triggers as the cleanup step begins.
            let at = if m == Mutation::EndStepTriggerLate {
                CLEANUP
            } else {
                END
            };
            (On::Step(at), seat::YOU)
        },
    },
    TriggerWord {
        name: "each-end-step",
        on: |_| (On::Step(END), seat::ANY),
    },
    TriggerWord {
        // CR 508.1, 508.4: "whenever you attack"-type triggers see a declared attacker only.
        name: "attacks",
        on: |_| (On::Attacks, seat::YOU),
    },
    TriggerWord {
        name: "main1",
        on: |_| (On::Step(MAIN1), seat::YOU),
    },
    TriggerWord {
        name: "main2",
        on: |_| (On::Step(MAIN2), seat::YOU),
    },
];

/// `control::step::id` numbers.
const MAIN1: u8 = 3;
const BEGIN_COMBAT: u8 = 4;
const END_COMBAT: u8 = 8;
const MAIN2: u8 = 9;
const END: u8 = 10;
const CLEANUP: u8 = 11;

/// The `turns` lane's part of def `i`'s row.
pub(super) fn row(
    _d: &Def,
    _i: usize,
    _ids: &mut Ids,
    _mutation: Mutation,
    _row: &mut Row,
) -> Result<(), String> {
    Ok(())
}

/// The `turns` lane's links between rows, after every row is built.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}
