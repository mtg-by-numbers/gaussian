//! `gx-scenario::run::engine::program::cr2_turns`: the `turns` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_turns::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Instr, Opcode};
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
            // CR 511.2, 725.2e: broken, it triggers as the second main phase begins.
            let at = if matches!(
                m,
                Mutation::EndCombatTriggerLate | Mutation::EndCombatTriggersEndOfCombat
            ) {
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
            // CR 513.1, 725.1e: broken, it triggers as the cleanup step begins.
            let at = if matches!(
                m,
                Mutation::EndStepTriggerLate | Mutation::EndTurnTriggersEndStep
            ) {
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
    // CR 303.4, 603.2: "the upkeep of enchanted creature's controller".
    TriggerWord {
        name: "host-upkeep",
        on: |m| {
            let who = if m == Mutation::HostUpkeepIsYours {
                seat::YOU
            } else {
                seat::HOST_CONTROLLER
            };
            (On::Step(m.upkeep_trigger()), who)
        },
    },
    TriggerWord {
        name: "main1",
        on: |m| {
            let at = if m == Mutation::MainPhasesSwapped {
                MAIN2
            } else {
                MAIN1
            };
            (On::Step(at), seat::YOU)
        },
    },
    TriggerWord {
        name: "main2",
        on: |m| {
            let at = if m == Mutation::MainPhasesSwapped {
                MAIN1
            } else {
                MAIN2
            };
            (On::Step(at), seat::YOU)
        },
    },
];

/// `control::step::id` numbers.
const MAIN1: u8 = 3;
const BEGIN_COMBAT: u8 = 4;
const END_COMBAT: u8 = 8;
const MAIN2: u8 = 9;
const END: u8 = 10;
const CLEANUP: u8 = 11;

/// Removes every `want` op from `ops` (only if `guard` is present,
/// or unconditionally when `guard` is `None`).
fn neuter(ops: &mut Vec<Op>, want: Opcode, guard: Option<Opcode>) {
    let has_guard = guard.is_none_or(|g| {
        ops.iter()
            .any(|&o| Instr::decode(o).is_ok_and(|i| i.op == g))
    });
    if !has_guard {
        return;
    }
    ops.retain(|&o| !Instr::decode(o).is_ok_and(|i| i.op == want));
}

/// The `turns` lane's part of def `i`'s row.
pub(super) fn row(
    _d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    let edit = match mutation {
        Mutation::EndTurnDoesNothing => Some((Opcode::EndTurn, None)),
        Mutation::EndTurnSkipsSba => Some((Opcode::DealDamage, Some(Opcode::EndTurn))),
        Mutation::EndCombatDoesNothing => Some((Opcode::EndCombat, None)),
        Mutation::EndCombatSkipsSba => Some((Opcode::DealDamage, Some(Opcode::EndCombat))),
        _ => None,
    };
    if let Some((want, guard)) = edit {
        neuter(&mut row.ops, want, guard);
        for ab in &mut row.abilities {
            neuter(&mut ab.ops, want, guard);
        }
    }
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
