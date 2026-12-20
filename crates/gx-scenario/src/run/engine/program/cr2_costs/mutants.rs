//! `gx-scenario::run::engine::program::cr2_costs::mutants`: the wrong card
//! tables of the `costs` lane's mutant group, moved out of the parent unchanged.

use super::super::{Row, ScenarioProgram};
use crate::dsl::Def;
use crate::run::engine::mutant::cr2_costs::M;
use gx_prog::casting;

/// CR 601.3 broken: the permission ignores the subtype its word names. The
/// wrong engine reads the card table's first subtype for every yard cast
/// instead, so a permanent of any subtype its controller controls satisfies
/// the condition.
pub(super) fn ignore_yard_condition(p: &mut ScenarioProgram) {
    let first = p
        .rows
        .iter()
        .flat_map(|r| r.subtypes.iter().copied())
        .find(|&id| id != 0);
    let Some(id) = first else { return };
    for row in p.rows.iter_mut() {
        for c in row.casting.iter_mut().filter(|c| c.yard()) {
            c.yard_subtype = id.saturating_add(1);
        }
    }
}

/// Drops a sacrificing-power leg's power record: the leg becomes a plain
/// sacrifice of another permanent, so the ability's X stays 0 (CR 400.7j).
/// With `mana_only` only a mana ability's leg goes, the case the engine read
/// as X = 0 before the frame carried it (CR 605.3b).
fn power_leg_ignored(row: &mut Row, mana_only: bool) {
    row.abilities.iter_mut().for_each(|a| {
        if mana_only && !a.mana {
            return;
        }
        for l in a.legs.iter_mut() {
            if l.kind == gx_prog::spell::leg::SACRIFICE_OTHER_POWER {
                l.kind = gx_prog::spell::leg::SACRIFICE_OTHER;
            }
        }
    });
}

/// The wrong card tables of the lane's mutant group.
/// The cost-reduction and tap-pay arms of [`mutants`] (affinity, per-counter
/// and per-power reductions, convoke and improvise, gift-only targets).
fn reduction_mutants(m: M, row: &mut Row) {
    match m {
        // CR 601.2f broken: a per-counter cost reduction applies once instead
        // of once for each matching counter on its source permanent.
        M::PerCounterOnce => {
            for c in row.cost_mods.iter_mut().filter(|c| c.per_counter != 0) {
                c.per_counter = 0;
            }
        }
        // CR 601.2f, 607.2 broken: a modifier that reads its source's chosen
        // type is built with the choice unread, so it applies to nothing.
        M::ChosenCostModUnfilled => row.cost_mods.retain(|c| !c.filter.reads_chosen()),
        // CR 601.2f, 118.7a broken: a counted reduction reads only the caster's permanents.
        M::CountReductionOwnOnly => {
            for c in row.casting.iter_mut() {
                c.flags &= !casting::flag::ANY_CONTROLLER;
            }
        }
        // CR 601.2f, 118.7a broken: a graveyard count takes cards of every type.
        M::YardCountIgnoresType => {
            for c in row.casting.iter_mut().filter(|c| c.from_yard()) {
                c.per_types = u16::MAX;
            }
        }
        // CR 601.2f broken: a total-power self reduction reduces the cost by nothing.
        M::PowerReductionCountsNothing => {
            row.casting.retain(|c| !c.per_power());
        }
        // CR 702.66, 702.66a broken: delve records are dropped.
        M::DelveIgnored => {
            row.casting.retain(|c| !c.delve());
        }
        // CR 702.174m broken: a gift-only target is chosen whether or not
        // the gift was promised.
        M::GiftOnlyAlwaysChosen => row.targets.iter_mut().for_each(|t| t.gift_only = false),
        _ => {}
    }
}

pub(super) fn mutants(m: M, d: &Def, row: &mut Row) -> Result<(), String> {
    match m {
        // CR 107.4d broken: {0} is one generic mana.
        M::ZeroCostCharged if d.cost.as_deref() == Some("{0}") => {
            row.cost[gx_prog::spell::GENERIC] = 1;
        }
        // CR 107.3g broken: X in a cost adds 2 to the mana value off the stack.
        M::XCountsOffStack if d.x => row.face.mana_value = row.face.mana_value.saturating_add(2),
        // CR 602.1b, 602.5 broken: "activate only if you control ..." is dropped.
        M::RequiresControlIgnored => row.abilities.iter_mut().for_each(|a| {
            a.legs
                .retain(|l| l.kind != gx_prog::spell::leg::REQUIRES_CONTROL);
        }),
        // CR 400.7j broken: the power of the permanent a cost sacrifices is
        // never recorded, so the ability's X stays 0 (the leg is a plain
        // sacrifice of another permanent).
        M::PaidPowerIgnored => power_leg_ignored(row, false),
        // CR 400.7j, 605.3b broken: a mana ability's sacrificing-power leg
        // records nothing, so its X stays 0. Every other ability keeps the
        // leg (it has a stack object to carry the value).
        M::ManaPaidPowerIgnored => power_leg_ignored(row, true),
        // CR 702.122a broken: a crew leg stops after one creature whatever the
        // total, so it needs 1 power and offers `DONE` at once.
        M::CrewCountsOne => row.abilities.iter_mut().for_each(|a| {
            for l in a
                .legs
                .iter_mut()
                .filter(|l| l.kind == gx_prog::spell::leg::TAP_POWER)
            {
                l.n = 1;
            }
        }),
        // CR 202.3a broken: no mana cost reads as value 1.
        M::NoCostValueOne if d.cost.is_none() => row.face.mana_value = 1,
        // CR 202.3 broken: the cost's amount of mana is not counted.
        M::ManaValueZero => row.face.mana_value = 0,
        M::CountReductionOwnOnly
        | M::YardCountIgnoresType
        | M::PerCounterOnce
        | M::ChosenCostModUnfilled
        | M::PowerReductionCountsNothing
        | M::DelveIgnored
        | M::GiftOnlyAlwaysChosen => reduction_mutants(m, row),
        // CR 702.75 broken: `HIDEAWAY` is an op the engine never runs (see
        // the group's `text` hook).
        // CR 107.18, 700.2i broken: no weight sum is too much.
        M::ModeBudgetIgnored => row.mode_extra.0.clear(),
        // CR 700.2d broken: a mode that repeats is chosen once at most.
        M::RepeatedModeRunsOnce if row.mode_extra.2 != 0 => row.mode_pick.max = 1,
        // CR 700.2h broken: the first mode's own cost is dropped.
        M::SpreeFirstModeFree => row
            .mode_extra
            .1
            .iter_mut()
            .take(1)
            .for_each(|c| *c = [0; 8]),
        M::AltCostAdded | M::NoCostBlocksAlt | M::KickerCostFree => {
            alt_and_no_cost_mutants(m, d, row);
        }
        M::ZeroCostCharged
        | M::XCountsOffStack
        | M::TapLegSkipsTap
        | M::NoCostValueOne
        | M::KickerFlagLost
        | M::KickedCondIgnored
        | M::PendingLkiDropped
        | M::StackXForgotten
        | M::ModesRunFirstOnly
        | M::RepeatedModeRunsOnce
        | M::YardCastIgnoresCondition
        | M::GiftNeverPromised
        | M::GiftForgottenOnLeaving
        | M::HideawayIgnored
        | M::SacrificeRecordsPower
        | M::SacrificeAsXNeverSelf => {}
    }
    Ok(())
}

/// Alternative-cost, no-mana-cost, and kicker mutants (CR 118.6a, 118.8b, 118.9, 702.33).
fn alt_and_no_cost_mutants(m: M, d: &Def, row: &mut Row) {
    match m {
        // CR 702.33a-c, 118.8b broken: kicker and multikicker charge zero mana.
        M::KickerCostFree => {
            for c in row.casting.iter_mut().filter(|c| c.is_kick()) {
                c.pips = [0; 8];
            }
        }
        // CR 118.9 broken: the alternative cost is paid on top of the mana cost.
        M::AltCostAdded => {
            for c in row.casting.iter_mut().filter(|c| c.flashback()) {
                for (p, b) in c.pips.iter_mut().zip(row.cost) {
                    *p = p.saturating_add(b);
                }
            }
        }
        // CR 118.6a broken: an alternative cost on a no-cost card stays unpayable.
        M::NoCostBlocksAlt if d.cost.is_none() => {
            for c in row.casting.iter_mut().filter(|c| c.flashback()) {
                c.flags |= casting::flag::PRINTED;
            }
        }
        _ => {}
    }
}
