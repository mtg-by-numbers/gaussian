//! `gx-scenario::run::engine::program::cr2_combat`: the `combat` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_combat::TRIGGERS`).

use super::ability::{ABILITIES, ABILITY_ROUTINES};
use super::{
    Ids, Row, STATIC_ROUTINES, ScenarioProgram, TRIGGER_ROUTINES, TriggerWord, pips, routine, words,
};
use crate::dsl::{Def, LayerScope, Restriction, Scope};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_combat::M;
use crate::run::engine::mutant::pb2::M as Pb2M;
use crate::run::engine::mutant::pb3a::M as Pb3aM;
use gx_core::control::combat::require::GOAD;
use gx_prog::combat::{Check as CombatCheck, Kind as CheckKind, Scope as CheckScope};
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::{Cond, On, cond, seat, this};
use gx_view::ce::part::{Filter, Op, Part, Rel, Static, layer, static_cond, zone_bit};
use gx_view::chars::ch_flag;

/// Card type bit of a creature.
const CREATURE: u16 = 1 << 3;

/// A damage row's `seat` byte for combat damage to any player (`dmgtrig::bits`).
const COMBAT_DAMAGE: u8 = 1 << 4;

/// A damage row's `seat` byte for damage of any kind to an object, the row's
/// `this` and filter on the recipient (`dmgtrig::bits` `OBJECT | ON_RECIPIENT`).
const DEALT_DAMAGE: u8 = (1 << 2) | (1 << 5);

/// An attack row's `seat` byte: the defender is the ability's controller
/// (`gx_prog::spell::seat::DEFENDER`, CR 508.3a).
const DEFENDER: u8 = seat::DEFENDER;

/// An attack row's `seat` byte: the defender is the controller or a
/// planeswalker they control (`seat::WALKERS`, CR 508.3a).
const DEFENDER_OR_WALKERS: u8 = seat::DEFENDER | seat::WALKERS;

/// The damage words that trigger once per recipient of a batch.
const PER_RECIPIENT_WORDS: &[&str] = &["dealt-damage", "combat-damage-per-player", "excess-damage"];

/// The extra `this` bit of trigger word `word`: [`this::PER_RECIPIENT`] for a
/// per-recipient damage word (CR 603.2, 510.2, 120.3), dropped under
/// `PerRecipientPerSource` (the bit ignored: one trigger per source).
pub(super) fn this_bits(word: &str, m: Mutation) -> u8 {
    let per = if PER_RECIPIENT_WORDS.contains(&word) && m != Mutation::PerRecipientPerSource {
        this::PER_RECIPIENT
    } else {
        0
    };
    // CR 120.10: the excess word hears only the batch's excess damage.
    per | if word == "excess-damage" {
        this::EXCESS
    } else {
        0
    }
}

/// The `combat` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[
    // "Whenever a creature attacks" (CR 508.1m, 508.3a).
    TriggerWord {
        name: "attacks",
        on: |m| (attack_on(m), seat::ANY),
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
    // "Whenever a creature attacks you" (CR 508.3a): the defender is the
    // trigger's controller.
    TriggerWord {
        name: "attacked-you",
        on: |m| (attack_on(m), attack_seat(DEFENDER, m)),
    },
    // "Whenever a creature attacks you or a planeswalker you control" (CR
    // 508.3a).
    TriggerWord {
        name: "attacked-you-or-walkers",
        on: |m| (attack_on(m), attack_seat(DEFENDER_OR_WALKERS, m)),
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
    // "Whenever [a permanent matching filter] deals damage to an opponent" (CR 120.1, 603.2).
    TriggerWord {
        name: "damage-opponent",
        on: |_| (On::Damage, seat::OPPONENT),
    },
    // "Whenever this creature is dealt damage" (CR 120.3, 603.2): once per
    // batch however many sources dealt it, the amount their sum.
    TriggerWord {
        name: "dealt-damage",
        on: |m| (damage_on(m), DEALT_DAMAGE),
    },
    // "Whenever this creature is dealt excess damage" (CR 120.10): once per
    // batch, the amount the excess over the whole batch.
    TriggerWord {
        name: "excess-damage",
        on: |m| (damage_on(m), DEALT_DAMAGE),
    },
    // "Whenever one or more [filter] deal combat damage to a player" (CR
    // 510.2, 603.2): once per player dealt combat damage in the batch.
    TriggerWord {
        name: "combat-damage-per-player",
        on: |m| (damage_on(m), COMBAT_DAMAGE),
    },
    // "Whenever you attack" (CR 508.3d): once per combat, for the first
    // creature the controller declares.
    TriggerWord {
        name: "you-attack",
        on: |m| (attack_on(m), first_seat(seat::YOU | seat::FIRST, m)),
    },
    // "Whenever you're attacked" (CR 508.3b): once per combat, for the first
    // creature declared against the controller.
    TriggerWord {
        name: "you-are-attacked",
        on: |m| (attack_on(m), first_seat(DEFENDER | seat::FIRST, m)),
    },
    // "Whenever you attack a player" (CR 508.3e): once for each player the
    // controller attacks this combat.
    TriggerWord {
        name: "you-attack-a-player",
        on: |m| {
            let bits = if m == Mutation::Pb2(Pb2M::EachPlayerIgnored) {
                seat::YOU | seat::FIRST
            } else {
                seat::YOU | seat::FIRST | seat::EACH_PLAYER
            };
            (attack_on(m), first_seat(bits, m))
        },
    },
    // "Whenever a creature attacks and isn't blocked" (CR 508.3f, 509.3g):
    // the declaration of blockers, for each attacker it found unblocked.
    TriggerWord {
        name: "unblocked",
        on: |m| {
            let on = if m == Mutation::Pb3a(Pb3aM::UnblockedAtAttack) {
                On::Attacks
            } else {
                On::Unblocked
            };
            (on, seat::ANY)
        },
    },
    // "Whenever [a creature] becomes blocked by a creature" (CR 509.3d): a
    // block row whose object is the attacker, once per blocker.
    TriggerWord {
        name: "blocked-by",
        on: |_| (On::Blocks, seat::ATTACKER_SIDE),
    },
    // "Whenever a creature becomes blocked by N or more creatures" (CR
    // 509.3e): the declaration of blockers, the count in the event's `c`.
    TriggerWord {
        name: "blockers-declared",
        on: |m| {
            let on = if m == Mutation::Pb3a(Pb3aM::BlockerCountLive) {
                On::Blocks
            } else {
                On::BlockersDeclared
            };
            (on, seat::ANY)
        },
    },
];

/// An "once per combat" attack row's bits: `seat::FIRST` dropped under
/// `Pb2(FirstIgnored)`, so the row fires once per attacker instead (CR 508.3b,
/// 508.3d).
fn first_seat(bits: u8, m: Mutation) -> u8 {
    if m == Mutation::Pb2(Pb2M::FirstIgnored) {
        bits & !seat::FIRST
    } else {
        bits
    }
}

/// The event of a per-recipient damage word: blocks under `TriggerEventMisread`
/// (the wrong event, CR 603.2).
fn damage_on(m: Mutation) -> On {
    if m == Mutation::TriggerEventMisread {
        On::Blocks
    } else {
        On::Damage
    }
}

/// The event of an attack word: blocks under `AttacksReadAsBlocks`, the wrong
/// event (CR 508.1m, 508.3a).
fn attack_on(m: Mutation) -> On {
    if m == Mutation::AttacksReadAsBlocks {
        On::Blocks
    } else {
        On::Attacks
    }
}

/// An attack row's defender bits: none under `AttackTriggerIgnoresDefender`,
/// so the row fires for any attack (CR 508.3a).
fn attack_seat(bits: u8, m: Mutation) -> u8 {
    if m == Mutation::Cr2Combat(M::AttackTriggerIgnoresDefender) {
        seat::ANY
    } else {
        bits
    }
}

/// The `combat` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    // A rules effect (CR 613.11): the program must sweep for rule parts.
    row.rules |= !d.cr2_combat.cant.is_empty() || d.cr2_combat.goad || d.cr2_combat.unblockable;
    // `unblockable`: a spell's one effect on its target until end of turn
    // (an activated ability's `"ASM"` adds it itself: `ADD_EFFECT #0, r0, #1`).
    if d.cr2_combat.unblockable
        && !d.cr2_combat.goad
        && d.effects.list.is_empty()
        && d.does.is_none()
        && d.activated.is_empty()
    {
        row.ops = routine(Some("ADD_EFFECT #0, r0, #1; RET"))?;
    }
    // `goad`: the spell's one effect on its target until its controller's
    // next turn (duration code 5, CR 701.15a, 611.2b).
    if d.cr2_combat.goad && d.effects.list.is_empty() && d.does.is_none() {
        let until = if mutation == Mutation::Cr2Combat(M::GoadNeverEnds) {
            0
        } else {
            5
        };
        row.ops = routine(Some(&format!("ADD_EFFECT #0, r0, #{until}; RET")))?;
    }
    for c in &d.cr2_combat.checks {
        let drop = match c.kind {
            CheckKind::BlockRequire | CheckKind::BeBlockedRequire | CheckKind::LureRequire => {
                mutation == Mutation::Cr2Combat(M::BlockReqDropped)
            }
            CheckKind::AttackCost => mutation == Mutation::Cr2Combat(M::AttackCostDropped),
            CheckKind::BlockCost => mutation == Mutation::Cr2Combat(M::BlockCostDropped),
            // `BlockedByIgnored`: the check never reaches the declaration.
            CheckKind::CantBeBlockedBy => mutation == Mutation::Cr2Combat(M::BlockedByIgnored),
            // `MaxBlockersIgnored`: the limit never reaches the declaration.
            CheckKind::MaxBlockers => {
                mutation
                    == Mutation::M1L22(crate::run::engine::mutant::m1_l22::M::MaxBlockersIgnored)
            }
            CheckKind::AttackHostController
            | CheckKind::CantAttackYou
            | CheckKind::CantAttackUnless
            | CheckKind::GoadedBySource
            | CheckKind::BlockExtra
            | CheckKind::MayExert => false,
            CheckKind::None => true,
        };
        if drop {
            continue;
        }
        let cost = match &c.pips {
            // A blocker limit's count is a plain number, in the first pip byte.
            Some(s) if matches!(c.kind, CheckKind::MaxBlockers | CheckKind::BlockExtra) => {
                let n = s.parse::<u8>().map_err(|_| format!("blocker count {s}"))?;
                [n, 0, 0, 0, 0, 0, 0, 0]
            }
            Some(s) => pips(s, false)?,
            None => [0; 8],
        };
        // `TaxIgnoresWalkers`: the seat-and-planeswalkers scope is served as
        // the seat alone (CR 508.1h broken).
        let scope = match c.scope {
            CheckScope::AttackingYouOrYours
                if mutation == Mutation::Cr2Combat(M::TaxIgnoresWalkers) =>
            {
                CheckScope::AttackingYou
            }
            s => s,
        };
        // `TaxIgnoresCondition`: the check is served with no game-state
        // condition, so it is charged whether or not its source is untapped
        // or attacking (CR 611.3a broken).
        let flags = if mutation == Mutation::Cr2Combat(M::TaxIgnoresCondition) {
            0
        } else {
            c.flags
        };
        row.combat_checks.push(CombatCheck {
            kind: c.kind,
            scope,
            flags,
            pips: cost,
            who: match &c.who {
                Some(w) => words::words_filter(w, zone_bit::BATTLEFIELD, ids, mutation)?,
                None => ProgFilter::ANY,
            },
            by: match &c.by {
                Some(b) => words::words_filter(b, zone_bit::BATTLEFIELD, ids, mutation)?,
                None => ProgFilter::ANY,
            },
        });
    }
    Ok(())
}

/// Whom a `cant-attack` or `cant-block` word affects.
fn filter(s: Scope) -> Filter {
    match s {
        Scope::This => Filter::SELF,
        Scope::Attached => Filter::ATTACHED,
        _ => Filter {
            types_any: CREATURE,
            ctl: match s {
                Scope::YourCreatures | Scope::OthersYours => Rel::You,
                Scope::Opponents => Rel::Opponent,
                _ => Rel::Any,
            },
            other: matches!(s, Scope::OtherCreatures | Scope::OthersYours),
            ..Filter::default()
        },
    }
}

/// The part `unblockable` makes on def `i`'s `key` (a spell's effect). A def
/// with an activated ability has it on the first one (routine
/// `ABILITY_ROUTINES + row * 8`, part 0) instead.
fn unblockable_part(
    p: &mut ScenarioProgram,
    d: &Def,
    i: usize,
    key: (u16, u8),
    mutation: Mutation,
) {
    let key = if d.activated.is_empty() {
        key
    } else {
        let r = u16::try_from(i * ABILITIES).ok();
        (
            r.and_then(|r| ABILITY_ROUTINES.checked_add(r)).unwrap_or(0),
            0,
        )
    };
    // `EvasionIgnored`: the part sets no rule bit.
    let bit = if mutation == Mutation::EvasionIgnored {
        0
    } else {
        ch_flag::CANT_BE_BLOCKED >> ch_flag::RULE_SHIFT
    };
    p.effects.insert(
        key,
        Part {
            ext: 0,
            layer: layer::RULES,
            op: Op::Rule,
            arg: u64::from(bit),
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::default(),
        },
    );
}

/// Sets the "unless" condition of the static at index `k` of `row` (CR 508.1c,
/// 509.1b): `ce` never builds the static; combat checks the "unless" at
/// declaration. A plain restriction sets nothing.
fn set_unless(row: &mut Row, k: usize, n: u8, mutation: Mutation) {
    let Some((code, arg)) = unless_cond(n, mutation) else {
        return;
    };
    if row.static_conds.len() <= k {
        row.static_conds.resize(k + 1, static_cond::NONE);
    }
    if let Some(cell) = row.static_conds.get_mut(k) {
        *cell = code;
    }
    if row.static_args.len() <= k {
        row.static_args.resize(k + 1, (0, 0));
    }
    if let Some(cell) = row.static_args.get_mut(k) {
        *cell = arg;
    }
}

/// The static condition and argument of a `cant-attack`/`cant-block` word
/// with `unless-controls-power n` (CR 508.1c, 509.1b): `UNLESS_OTHER_POWER`
/// with `(0, n)`. None for a plain restriction: either the word has no
/// "unless", or `UnlessDropped` serves none and the static stays a plain
/// restriction. `UnlessThresholdOffByOne` reads one power higher.
fn unless_cond(n: u8, mutation: Mutation) -> Option<(u8, (u16, u8))> {
    if n == 0 || mutation == Mutation::Cr2Combat(M::UnlessDropped) {
        return None;
    }
    let n = if mutation == Mutation::Cr2Combat(M::UnlessThresholdOffByOne) {
        n.saturating_add(1)
    } else {
        n
    };
    Some((static_cond::UNLESS_OTHER_POWER, (0, n)))
}

/// Links `cant-attack`, `cant-block` and `must-attack` statics for every def.
fn link_cant(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        let has_must = d
            .cr2_combat
            .cant
            .iter()
            .any(|c| c.what == Restriction::MustAttack);
        for c in &d.cr2_combat.cant {
            if c.what == Restriction::Attack
                && mutation == Mutation::Cr2Combat(M::CantYieldsToRequirement)
                && has_must
            {
                continue;
            }
            let Some(row) = p.rows.get_mut(i) else {
                continue;
            };
            let k = row.statics.len();
            let r = u16::try_from(i * 8 + k)
                .ok()
                .filter(|_| k < 8)
                .and_then(|r| STATIC_ROUTINES.checked_add(r))
                .ok_or_else(|| (i, "at most 8 static abilities".to_string()))?;
            let bad_unless = c.unless_power > 0
                && mutation == Mutation::Cr2Combat(M::UnlessIgnoresZoneAndSelfOnly);
            row.statics.push(Static {
                routine: r,
                parts: 1,
                zones: if bad_unless { zone_bit::GRAVEYARD } else { 0 },
            });
            set_unless(row, k, c.unless_power, mutation);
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
            let part_filter = if bad_unless {
                Filter {
                    self_only: false,
                    other: true,
                    ..Filter::default()
                }
            } else {
                filter(c.scope)
            };
            p.parts.insert(
                r,
                Part {
                    ext: 0,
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
                    filter: part_filter,
                },
            );
        }
    }
    Ok(())
}

/// The trigger-time test of `if-had-counters` (CR 603.10a, 603.4), as
/// `gx-compile` writes it, on every triggered ability of the def:
/// `SUBJECT_HAD_COUNTERS`. `HadCountersAlwaysTrue` writes none, so the
/// trigger fires for any creature that leaves, and so does
/// `InterveningOnResolveOnly` (the test is the row's alone, never run again
/// as the ability resolves).
fn link_had_counters(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    let always = Mutation::M1L22(crate::run::engine::mutant::m1_l22::M::HadCountersAlwaysTrue);
    if mutation == always || mutation == Mutation::InterveningOnResolveOnly {
        return Ok(());
    }
    for (i, d) in defs
        .iter()
        .enumerate()
        .filter(|(_, d)| d.cr2_combat.had_counters)
    {
        for k in 0..d.triggered.len() {
            let rid = TRIGGER_ROUTINES + (i * ABILITIES + k) as u16;
            let c = Cond {
                kind: cond::SUBJECT_HAD_COUNTERS,
                ..Cond::NONE
            };
            if p.conds.insert(rid, c).is_some() {
                return Err((i, "the trigger already has a condition".into()));
            }
        }
    }
    Ok(())
}

/// The `combat` lane's links between rows, after every row is built.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    link_cant(p, defs, mutation)?;
    link_had_counters(p, defs, mutation)?;
    for (i, d) in defs.iter().enumerate() {
        // The goad and unblockable parts follow the spell's other effect
        // parts (CR 701.15b).
        let at = d.effects.list.len()
            + d.cr2_layers
                .list
                .iter()
                .filter(|l| matches!(l.scope, LayerScope::Effect(_)))
                .count();
        let at = u8::try_from(at).map_err(|_| (i, "too many effect parts".to_string()))?;
        let key = (u16::try_from(i + 1).unwrap_or(u16::MAX), at);
        if d.cr2_combat.unblockable && !d.cr2_combat.goad {
            unblockable_part(p, d, i, key, mutation);
        }
        if !d.cr2_combat.goad {
            continue;
        }
        p.effects.insert(
            key,
            Part {
                ext: 0,
                layer: layer::RULES,
                op: Op::Rule,
                // `GoadRequiresNothing`: the part sets no rule bit.
                arg: if mutation == Mutation::Cr2Combat(M::GoadRequiresNothing) {
                    0
                } else {
                    u64::from(ch_flag::MUST_ATTACK >> ch_flag::RULE_SHIFT)
                },
                // `p == GOAD` makes the requirement a goad: attack a player
                // other than the record's controller (CR 701.15b).
                p: if mutation == Mutation::Cr2Combat(M::GoadAvoidsNoOne) {
                    0
                } else {
                    GOAD
                },
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::default(),
            },
        );
    }
    Ok(())
}
