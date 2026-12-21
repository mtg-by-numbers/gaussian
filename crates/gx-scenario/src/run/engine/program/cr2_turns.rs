//! `gx-scenario::run::engine::program::cr2_turns`: the `turns` lane's card-table
//! words compiled for the engine. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_turns::TRIGGERS`).

use super::ability::{ABILITIES, TRIGGER_ROUTINES};
use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::{Cond, On, cond, seat};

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
    // CR 503.1, 500.1: "at the beginning of your first upkeep"; `link` adds the
    // test of the turns its controller has begun.
    TriggerWord {
        name: "first-upkeep",
        on: |m| (On::Step(m.upkeep_trigger()), seat::YOU),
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
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    // CR 113.6b, 903.6: the def's triggers work in the command zone alone.
    if d.cr2_turns.in_command {
        for t in &mut row.triggers {
            t.command = true;
        }
    }
    let edit = match mutation {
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

/// The `turns` lane's links between rows, after every row is built: a
/// `first-upkeep` trigger tests that the player whose upkeep it is has begun
/// one turn (`cond::ACTIVE_TURNS`; CR 503.1, 500.1). Wrong compile
/// (`FirstUpkeepIsEveryUpkeep`): the word adds no test.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    if mutation == Mutation::FirstUpkeepIsEveryUpkeep {
        return Ok(());
    }
    for (i, d) in defs.iter().enumerate() {
        for (k, t) in d.triggered.iter().enumerate() {
            if t.on == "first-upkeep" {
                let routine = TRIGGER_ROUTINES + (i * ABILITIES + k) as u16;
                let first = Cond {
                    kind: cond::ACTIVE_TURNS,
                    cmp: gx_prog::filter::cmp::EQ,
                    value: 1,
                    ..Cond::NONE
                };
                p.conds.insert(routine, first);
            }
        }
    }
    Ok(())
}
