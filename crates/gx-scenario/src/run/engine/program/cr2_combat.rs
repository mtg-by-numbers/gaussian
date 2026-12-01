//! `gx-scenario::run::engine::program::cr2_combat`: the `combat` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_combat::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use gx_prog::spell::{On, seat};

/// A damage row's `seat` byte for combat damage to any player (`dmgtrig::bits`).
const COMBAT_DAMAGE: u8 = 1 << 4;

/// The `combat` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[
    // "Whenever a creature attacks" (CR 508.1m, 508.3a).
    TriggerWord {
        name: "attacks",
        on: |m| {
            let on = if m == Mutation::AttacksReadAsBlocks {
                On::Blocks
            } else {
                On::Attacks
            };
            (on, seat::ANY)
        },
    },
    // "Whenever a creature you control attacks" (CR 508.3c).
    TriggerWord {
        name: "attacks-you",
        on: |m| {
            let who = if m == Mutation::AttacksYouReadAsAny {
                seat::ANY
            } else {
                seat::YOU
            };
            (On::Attacks, who)
        },
    },
    // "Whenever a creature blocks" (CR 509.1i, 509.3a).
    TriggerWord {
        name: "blocks",
        on: |m| {
            let on = if m == Mutation::BlocksReadAsAttacks {
                On::Attacks
            } else {
                On::Blocks
            };
            (on, seat::ANY)
        },
    },
    // "Whenever a creature deals combat damage to a player" (CR 510.3a):
    // `gx-core`'s damage row bits, combat only, a player the recipient.
    TriggerWord {
        name: "combat-damage",
        on: |m| {
            let on = if m == Mutation::DamageReadAsBlocks {
                On::Blocks
            } else {
                On::Damage
            };
            (on, COMBAT_DAMAGE)
        },
    },
    // "Whenever a creature you control blocks".
    TriggerWord {
        name: "blocks-you",
        on: |_| (On::Blocks, seat::YOU),
    },
];

/// The `combat` lane's part of def `i`'s row.
pub(super) fn row(
    _d: &Def,
    _i: usize,
    _ids: &mut Ids,
    _mutation: Mutation,
    _row: &mut Row,
) -> Result<(), String> {
    Ok(())
}

/// The `combat` lane's links between rows, after every row is built.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}
