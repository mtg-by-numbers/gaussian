//! `gx-scenario::run::engine::program::cr2_costs::mutants`: the wrong card
//! tables of the `costs` lane's mutant group, moved out of the parent unchanged.

use super::super::{Row, ScenarioProgram};
use crate::dsl::Def;
use crate::run::engine::mutant::cr2_costs::M;
use gx_prog::casting;
use gx_prog::costmod::{self, CostMod};
use gx_prog::spell::GENERIC;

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

/// Mutates every cost-reduction modifier on `row` with `f`.
fn on_reductions(row: &mut Row, mut f: impl FnMut(&mut CostMod)) {
    for c in row
        .cost_mods
        .iter_mut()
        .filter(|c| c.flags & costmod::flag::INCREASE == 0)
    {
        f(c);
    }
}

/// The wrong card tables of the lane's mutant group.
/// The cost-reduction and tap-pay arms of [`mutants`] (affinity, per-counter
/// and per-power reductions, convoke and improvise, gift-only targets).
fn reduction_mutants(m: M, row: &mut Row) {
    match m {
        // CR 702.41a broken: affinity reduces the cost by nothing.
        M::AffinityCountsNothing => {
            row.casting.retain(|c| !c.per_type());
        }
        // CR 702.41b broken: instances of affinity are not cumulative, only
        // the first one reduces the cost.
        M::AffinityFirstOnly => {
            let mut seen = false;
            row.casting
                .retain(|c| !c.per_type() || !std::mem::replace(&mut seen, true));
        }
        // CR 702.41a, 205.3 broken: affinity for a subtype counts every
        // permanent its caster controls regardless of subtype.
        M::AffinitySubtypeCountsAll => {
            for c in row
                .casting
                .iter_mut()
                .filter(|c| c.per_type() && c.subtype != 0)
            {
                c.per_types = u16::MAX;
                c.subtype = 0;
            }
        }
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
        // CR 702.51a, 702.126a broken: convoke and improvise tap-pay records are dropped.
        M::ConvokeIgnored => {
            row.casting.retain(|c| !c.tap_pay());
        }
        // CR 702.51b, 702.126b broken: convoke and improvise are read as a
        // cost reduction applied while the total is determined (the generic
        // part is gone), not a payment made after it is locked.
        M::ConvokeAsReduction => {
            if row.casting.iter().any(|c| c.tap_pay()) {
                row.cost[GENERIC] = 0;
            }
        }
        // CR 702.66, 702.66a broken: delve records are dropped.
        M::DelveIgnored => {
            row.casting.retain(|c| !c.delve());
        }
        // CR 702.66b broken: delve is read as a cost reduction while the total
        // is determined, not a payment made after it is locked.
        M::DelveAsReduction => {
            if row.casting.iter().any(|c| c.delve()) {
                row.cost[GENERIC] = 0;
            }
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
        // CR 118.1 broken: an ability's cost parts past mana and tap are not paid.
        M::CostPartDropped => row.abilities.iter_mut().for_each(|a| a.legs.clear()),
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
        // CR 118.7 broken: no reduction or increase of a cost applies.
        M::ModsDropped => {
            row.cost_mods.clear();
            row.casting.retain(|c| !c.reduces());
        }
        M::CountReductionOwnOnly
        | M::YardCountIgnoresType
        | M::AffinityCountsNothing
        | M::AffinityFirstOnly
        | M::AffinitySubtypeCountsAll
        | M::PerCounterOnce
        | M::ChosenCostModUnfilled
        | M::PowerReductionCountsNothing
        | M::ConvokeIgnored
        | M::ConvokeAsReduction
        | M::DelveIgnored
        | M::DelveAsReduction
        | M::GiftOnlyAlwaysChosen => reduction_mutants(m, row),
        // CR 702.75 broken: `HIDEAWAY` is an op the engine never runs (see
        // the group's `text` hook).
        // CR 118.7a broken: a generic reduction takes from the first coloured pip.
        M::GenericReducesColour => on_reductions(row, |c| {
            c.pips[3] = c.pips[3].saturating_add(c.pips[GENERIC]);
            c.pips[GENERIC] = 0;
        }),
        // CR 118.7b broken: a coloured reduction the cost has no pip for is lost.
        M::ColouredReductionLost => on_reductions(row, |c| c.pips[..5].fill(0)),
        // CR 118.7c broken: a coloured reduction takes at most one pip of its colour.
        M::ColouredSurplusLost => on_reductions(row, |c| {
            c.pips[..5].iter_mut().for_each(|p| *p = (*p).min(1));
        }),
        // CR 118.7d broken: a {C} reduction takes at most one {C} pip.
        M::ColourlessSurplusLost => on_reductions(row, |c| c.pips[5] = c.pips[5].min(1)),
        // CR 118.7g broken: a snow reduction is dropped.
        M::SnowReductionLost => on_reductions(row, |c| c.pips[gx_prog::spell::SNOW] = 0),
        // CR 702.120a broken: a mode past the first costs nothing more.
        M::SurchargeFree => row.mode_pick.surcharge = [0; 8],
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
        // CR 118.8 broken: an additional cost is not paid.
        M::AdditionalDropped => row.additional = [0; 8],
        // CR 118.8d broken: an additional cost counts in the mana value.
        M::AdditionalInManaValue => {
            let n = row.additional.iter().fold(0u8, |a, &p| a.saturating_add(p));
            row.face.mana_value = row.face.mana_value.saturating_add(n);
        }
        M::AltCostAdded
        | M::AltCostCompulsory
        | M::AltCostIsManaValue
        | M::NoCostCastable
        | M::NoCostIncreaseCastable
        | M::NoCostBlocksAlt
        | M::KickerCostFree => alt_and_no_cost_mutants(m, d, row),
        M::ZeroCostCharged
        | M::XCountsOffStack
        | M::TapLegSkipsTap
        | M::NoCostValueOne
        | M::KickerFlagLost
        | M::KickedCondIgnored
        | M::KickedWithAnyKick
        | M::PendingLkiDropped
        | M::ActivatedSourceLkiDropped
        | M::StackXForgotten
        | M::ModesRunFirstOnly
        | M::RepeatedModeRunsOnce
        | M::FlashbackStaysInGraveyard
        | M::IdentityLifeIsFixed
        | M::YardCastIgnoresCondition
        | M::GiftNeverPromised
        | M::GiftForgottenOnLeaving
        | M::HideawayIgnored
        | M::SacrificeRecordsPower
        | M::SacrificeAsXNeverSelf => {}
    }
    Ok(())
}

/// Alternative-cost, no-mana-cost, and kicker mutants (CR 118.6, 118.6a, 118.8b, 118.9, 702.33).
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
        // CR 118.9b broken: the alternative cost is compulsory, in every zone.
        M::AltCostCompulsory => {
            if let Some(c) = row.casting.iter().find(|c| c.flashback()) {
                row.cost = c.pips;
            }
        }
        // CR 118.9c broken: the alternative cost is the mana value.
        M::AltCostIsManaValue => {
            if let Some(c) = row.casting.iter().find(|c| c.flashback()) {
                row.face.mana_value = c.pips.iter().fold(0u8, |a, &p| a.saturating_add(p));
            }
        }
        // CR 118.6 broken: no mana cost reads as {0} and is castable.
        M::NoCostCastable if d.cost.is_none() => row.face.no_cost = false,
        // CR 118.6a broken: an additional cost makes an unpayable cost castable.
        M::NoCostIncreaseCastable if d.cost.is_none() && d.cr2_costs.additional.is_some() => {
            row.face.no_cost = false;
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
