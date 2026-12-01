//! `gx-scenario::run::engine::program::cr2_combat`: the `combat` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_combat::TRIGGERS`).

use super::{Ids, Row, STATIC_ROUTINES, ScenarioProgram, TriggerWord};
use crate::dsl::{Def, Restriction, Scope};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_combat::M;
use gx_prog::spell::{On, seat};
use gx_view::ce::part::{Filter, Op, Part, Rel, Static, layer};
use gx_view::chars::ch_flag;

/// Card type bit of a creature.
const CREATURE: u16 = 1 << 3;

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
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    _mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    // A rules effect (CR 613.11): the program must sweep for rule parts.
    row.rules |= !d.cr2_combat.cant.is_empty();
    Ok(())
}

/// Whom a `cant-attack` or `cant-block` word affects.
fn filter(s: Scope) -> Filter {
    match s {
        Scope::This => Filter::SELF,
        Scope::Attached => Filter::ATTACHED,
        _ => Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: match s {
                Scope::YourCreatures | Scope::OthersYours => Rel::You,
                Scope::Opponents => Rel::Opponent,
                _ => Rel::Any,
            },
            other: matches!(s, Scope::OtherCreatures | Scope::OthersYours),
            attached: false,
        },
    }
}

/// The `combat` lane's links between rows, after every row is built.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        for c in &d.cr2_combat.cant {
            let Some(row) = p.rows.get_mut(i) else {
                continue;
            };
            let k = row.statics.len();
            let r = u16::try_from(i * 8 + k)
                .ok()
                .filter(|_| k < 8)
                .and_then(|r| STATIC_ROUTINES.checked_add(r))
                .ok_or_else(|| (i, "at most 8 static abilities".to_string()))?;
            row.statics.push(Static {
                routine: r,
                parts: 1,
                zones: 0,
            });
            let bit = match c.what {
                Restriction::Attack => ch_flag::CANT_ATTACK,
                Restriction::Block => ch_flag::CANT_BLOCK,
                Restriction::MustAttack
                    if mutation == Mutation::Cr2Combat(M::MustAttackDropped) =>
                {
                    continue;
                }
                Restriction::MustAttack if mutation == Mutation::Cr2Combat(M::MustAttackAsCant) => {
                    ch_flag::CANT_ATTACK
                }
                Restriction::MustAttack => ch_flag::MUST_ATTACK,
            };
            p.parts.insert(
                r,
                Part {
                    // `RulesAppliedEarly` sweeps the part with the object-
                    // changing layers, before layer 4 has made its types.
                    layer: if mutation == Mutation::Cr2Combat(M::RulesAppliedEarly) {
                        layer::L2
                    } else {
                        layer::RULES
                    },
                    op: Op::Rule,
                    arg: u64::from(bit >> ch_flag::RULE_SHIFT),
                    p: 0,
                    t: 0,
                    from_regs: false,
                    cda: false,
                    filter: filter(c.scope),
                },
            );
        }
    }
    Ok(())
}
