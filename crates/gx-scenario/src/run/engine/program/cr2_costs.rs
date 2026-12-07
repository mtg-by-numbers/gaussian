//! `gx-scenario::run::engine::program::cr2_costs`: the `costs` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_costs::TRIGGERS`).

use super::pips::pips;
use super::{ABILITIES, Ids, Row, ScenarioProgram, TRIGGER_ROUTINES, TriggerWord, words};
use crate::dsl::{Def, FilterWords};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_costs::M;
use gx_prog::casting::{self, Casting};
use gx_prog::costmod::{self, CostMod};
use gx_prog::spell::{Cond, GENERIC, Leg, ModePick, cond, leg};

/// The `costs` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// The `costs` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    let w = &d.cr2_costs;
    if let Some(m) = &w.additional {
        row.additional = pips(m, false)?;
    }
    for x in &w.mods {
        let flags = x.scope
            | if x.increase {
                costmod::flag::INCREASE
            } else {
                0
            };
        let filter = match &x.filter {
            Some(fw) => words::words_filter(fw, 0, ids, mutation)?,
            None => words::filter(x.types, &[], 0, ids, mutation)?,
        };
        row.cost_mods.push(CostMod {
            flags,
            per_counter: x.per_counter,
            pips: pips(&x.pips, false)?,
            filter,
        });
    }
    row.gift = w.gift;
    push_casting(d, ids, mutation, row)?;
    if let Some((min, max)) = w.modes_pick {
        row.mode_pick = ModePick {
            min,
            max,
            surcharge: pips(w.surcharge.as_deref().unwrap_or(""), false)?,
        };
    }
    if let Mutation::Cr2Costs(m) = mutation {
        mutants(m, d, row)?;
    }
    Ok(())
}

/// Appends the `costs` lane's casting records (self-reduction, flashback,
/// kicker, affinity, total-power reduction, convoke, improvise) to `row`.
fn push_casting(d: &Def, ids: &mut Ids, mutation: Mutation, row: &mut Row) -> Result<(), String> {
    let w = &d.cr2_costs;
    if let Some(m) = &w.self_reduce {
        row.casting.push(Casting {
            flags: casting::flag::REDUCE,
            pips: pips(m, false)?,
            ..Default::default()
        });
    }
    if let Some(m) = &w.alt {
        row.casting.push(Casting {
            flags: casting::flag::FLASHBACK,
            pips: pips(m, false)?,
            ..Default::default()
        });
    }
    for m in &w.kickers {
        row.casting.push(Casting {
            flags: casting::flag::KICK,
            pips: pips(m, false)?,
            ..Default::default()
        });
    }
    // CR 702.33a, 118.3: the kicker whose cost sacrifices permanents, after
    // the mana ones, as the front lowers it: the mana part in `pips`, the
    // sacrifice as the record's leg.
    if let Some(k) = &w.kicker_sac {
        row.casting.push(Casting {
            flags: casting::flag::KICK,
            pips: pips(&k.mana, false)?,
            alt: Leg {
                kind: leg::SACRIFICE,
                n: k.n,
                filter: words::words_filter(&k.filter, 0, ids, mutation)?,
            },
            ..Default::default()
        });
    }
    push_addl_leg(d, ids, mutation, row)?;
    // CR 118.9, 601.2b, 601.2h: an alternative cost that taps permanents, as
    // the front lowers it: the mana part in `pips`, the tap as the record's leg.
    if let Some(a) = &w.alt_tap {
        row.casting.push(Casting {
            flags: casting::flag::ALTERNATIVE,
            pips: pips(&a.mana, false)?,
            alt: Leg {
                kind: leg::TAP_UNTAPPED,
                n: a.n,
                filter: words::words_filter(&a.filter, 0, ids, mutation)?,
            },
            ..Default::default()
        });
    }
    if let Some(m) = &w.multikicker {
        row.casting.push(Casting {
            flags: casting::flag::MULTI,
            pips: pips(m, false)?,
            ..Default::default()
        });
    }
    push_counted(d, ids, row, mutation)?;
    if w.convoke {
        let per_types = crate::dsl::TYPES
            .iter()
            .position(|&t| t == "creature")
            .map_or(0, |i| 1u16 << i);
        row.casting.push(Casting {
            flags: casting::flag::TAP_PAY,
            pips: [1, 1, 1, 1, 1, 0, 0, 1],
            per_types,
            ..Default::default()
        });
    }
    if w.improvise {
        let per_types = crate::dsl::TYPES
            .iter()
            .position(|&t| t == "artifact")
            .map_or(0, |i| 1u16 << i);
        row.casting.push(Casting {
            flags: casting::flag::TAP_PAY,
            pips: [0, 0, 0, 0, 0, 0, 0, 1],
            per_types,
            ..Default::default()
        });
    }
    Ok(())
}

/// The counted reductions (CR 601.2f, 118.7a): affinity for a type or a
/// subtype, by total power, and by a count of objects.
fn push_counted(d: &Def, ids: &mut Ids, row: &mut Row, mutation: Mutation) -> Result<(), String> {
    let w = &d.cr2_costs;
    let mut one = [0u8; 8];
    one[GENERIC] = 1;
    for &per_types in &w.affinity {
        row.casting.push(Casting {
            flags: casting::flag::REDUCE | casting::flag::PER_TYPE,
            pips: one,
            per_types,
            ..Default::default()
        });
    }
    for name in &w.affinity_subtype {
        row.casting.push(Casting {
            flags: casting::flag::REDUCE | casting::flag::PER_TYPE,
            pips: one,
            subtype: ids.id(name),
            ..Default::default()
        });
    }
    for &per_types in &w.reduce_by_power {
        row.casting.push(Casting {
            flags: casting::flag::REDUCE | casting::flag::PER_POWER,
            pips: one,
            per_types,
            ..Default::default()
        });
    }
    for r in &w.reduce_by_count {
        if let Some(fw) = &r.target {
            // CR 601.2c, 601.2f: as the front lowers it, the target's filter in
            // the record's `alt.filter`.
            let mut alt = Casting::NONE.alt;
            alt.filter = words::words_filter(fw, 0, ids, mutation)?;
            row.casting.push(Casting {
                flags: casting::flag::REDUCE | casting::flag::TARGETS_MATCH,
                pips: pips(&r.mana, false)?,
                alt,
                ..Default::default()
            });
            continue;
        }
        let mut alt = Casting::NONE.alt;
        if let Some(fw) = &r.counted {
            // CR 601.2f: as the compile path emits it, the counted filter in
            // `alt.filter` with no type mask and no subtype.
            alt.filter = words::words_filter(fw, 0, ids, mutation)?;
        }
        row.casting.push(Casting {
            flags: casting::flag::REDUCE | casting::flag::PER_TYPE | r.flags,
            alt,
            pips: pips(&r.mana, false)?,
            per_types: r.types,
            subtype: r.subtype.as_deref().map_or(0, |s| ids.id(s)),
            at_least: r.at_least,
            ..Default::default()
        });
    }
    Ok(())
}

/// `Program::mode_pick` of spell routine `routine` (a row's routine is its
/// index + 1): its `modes-pick` and `surcharge` (CR 700.2, 702.120a).
pub(super) fn mode_pick(p: &ScenarioProgram, routine: u16) -> ModePick {
    let row = usize::from(routine)
        .checked_sub(1)
        .filter(|&r| r < super::BAND_ROWS);
    row.and_then(|r| p.rows.get(r))
        .map_or(ModePick::ONE, |r| r.mode_pick)
}

/// The `costs` lane's links between rows, after every row is built: the
/// permission at the card's own cost (CR 601.3), whose subtype id the whole
/// card table must have numbered first, and the wrong engines of the lane's
/// mutant group that read the table itself.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        let w = &d.cr2_costs;
        if let Some(name) = &w.yard_cast_while {
            // CR 601.3, 113.6: a permission at the card's own cost, held while
            // its controller controls a permanent with subtype `id`;
            // `yard_subtype` holds `id + 1` so 0 names no permission.
            let id = ids.id(name);
            let row = p
                .rows
                .get_mut(i)
                .ok_or_else(|| (i, "no row for the def".to_string()))?;
            row.casting.push(Casting {
                yard_subtype: id.saturating_add(1),
                ..Default::default()
            });
        }
        if w.if_gift && mutation != Mutation::InterveningOnResolveOnly {
            for k in 0..d.triggered.len() {
                let trig_rid = TRIGGER_ROUTINES + (i * ABILITIES + k) as u16;
                p.conds.insert(
                    trig_rid,
                    Cond {
                        kind: cond::GIFT_PROMISED,
                        ..Cond::NONE
                    },
                );
            }
        }
        if (w.if_kicked || w.if_kicked_with.is_some())
            && !matches!(
                mutation,
                Mutation::Cr2Costs(M::KickedCondIgnored) | Mutation::InterveningOnResolveOnly
            )
        {
            // CR 702.33f: a kicker index masks the test to its kick bit; the
            // mutant tests any kick instead.
            let value = match w.if_kicked_with {
                Some(n) if mutation != Mutation::Cr2Costs(M::KickedWithAnyKick) => {
                    gx_prog::casting::kick::bit(usize::from(n)) as i16
                }
                _ => 0,
            };
            for k in 0..d.triggered.len() {
                let trig_rid = TRIGGER_ROUTINES + (i * ABILITIES + k) as u16;
                p.conds.insert(
                    trig_rid,
                    Cond {
                        kind: cond::KICKED,
                        value,
                        ..Cond::NONE
                    },
                );
            }
        }
    }
    if mutation == Mutation::Cr2Costs(M::YardCastIgnoresCondition) {
        ignore_yard_condition(p);
    }
    Ok(())
}

/// CR 601.3 broken: the permission ignores the subtype its word names. The
/// wrong engine reads the card table's first subtype for every yard cast
/// instead, so a permanent of any subtype its controller controls satisfies
/// the condition.
fn ignore_yard_condition(p: &mut ScenarioProgram) {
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
        // CR 702.174m broken: a gift-only target is chosen whether or not
        // the gift was promised.
        M::GiftOnlyAlwaysChosen => row.targets.iter_mut().for_each(|t| t.gift_only = false),
        _ => {}
    }
}

fn mutants(m: M, d: &Def, row: &mut Row) -> Result<(), String> {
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

/// One "costs `per` less for each ..." leg (CR 601.2f, 118.7). The wrong
/// engine of M1T-2 counts nothing: the per-object amount is 0, so the whole
/// mana cost is charged.
pub(super) fn reduce_each(
    per: u8,
    fw: &FilterWords,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Leg, String> {
    Ok(Leg {
        kind: leg::REDUCE_EACH,
        n: if m == Mutation::ActivationReductionDropped {
            0
        } else {
            u16::from(per)
        },
        filter: words::words_filter(fw, 0, ids, m)?,
    })
}

/// One "costs `n` less if an opponent controls `k` or more ..." leg (CR 601.2f,
/// 118.7): `n` generic in the low byte, `k` in the high byte.
pub(super) fn reduce_if(
    n: u8,
    k: u8,
    fw: &FilterWords,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Leg, String> {
    Ok(Leg {
        kind: leg::REDUCE_IF,
        n: u16::from(n) | u16::from(k) << 8,
        filter: words::words_filter(fw, 0, ids, m)?,
    })
}

/// One "activate only if you control ..." leg (CR 602.1b, 602.5): `same_name`
/// asks for `n` permanents that share one name (CR 602.5b, 201.2).
pub(super) fn requires(
    same_name: bool,
    n: u16,
    fw: &FilterWords,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Leg, String> {
    Ok(Leg {
        kind: if same_name {
            leg::REQUIRES_SAME_NAME
        } else {
            leg::REQUIRES_CONTROL
        },
        n,
        filter: words::words_filter(fw, 0, ids, m)?,
    })
}

/// `cost untap-this` (CR 107.6): the `{Q}` leg, or under `UntapCostDropped` a
/// leg that asks and pays nothing (CR 602.2b, 107.6 broken).
pub(super) fn untap_leg(m: Mutation) -> Leg {
    let kind = if m == Mutation::UntapCostDropped {
        leg::REQUIRES_CONTROL
    } else {
        gx_prog::spell_legs::UNTAP_SELF
    };
    let n = u16::from(kind == gx_prog::spell_legs::UNTAP_SELF);
    Leg {
        kind,
        n,
        filter: gx_prog::filter::Filter::ANY,
    }
}

/// `cost exile-from-graveyard N "F"` (CR 118.3, 602.2b, 406.2) or
/// `cost return-from-graveyard N "F"` (CR 400.3). The wrong engine
/// `YardExileFromBattlefield` draws the cards from the battlefield instead of
/// the graveyard (the leg of a chosen permanent exiled).
pub(super) fn yard_leg(l: &crate::dsl::LegWord, ids: &mut Ids, m: Mutation) -> Result<Leg, String> {
    let (exile, n, fw) = match l {
        crate::dsl::LegWord::ExileFromGraveyard(n, fw) => (true, *n, fw),
        crate::dsl::LegWord::ReturnFromGraveyard(n, fw) => (false, *n, fw),
        _ => return Err("not a yard leg".into()),
    };
    let kind = if !exile {
        gx_prog::spell_legs::RETURN_FROM_GRAVEYARD
    } else if m == Mutation::YardExileFromBattlefield {
        leg::MOVE_EXILE
    } else {
        gx_prog::spell_legs::EXILE_FROM_GRAVEYARD
    };
    Ok(Leg {
        kind,
        n,
        filter: words::words_filter(fw, 0, ids, m)?,
    })
}

/// CR 601.2b, 601.2h, 118.8: the required discard or sacrifice, as the front
/// lowers it: the mana part in `pips` (and in the row's additional cost, as
/// the book sums its records), the part as the record's leg.
fn push_addl_leg(d: &Def, ids: &mut Ids, mutation: Mutation, row: &mut Row) -> Result<(), String> {
    let Some(a) = &d.cr2_costs.addl_leg else {
        return Ok(());
    };
    let mana = pips(&a.mana, false)?;
    for (t, m) in row.additional.iter_mut().zip(mana) {
        *t = t.saturating_add(m);
    }
    let (kind, filter) = match &a.filter {
        Some(fw) => (leg::SACRIFICE, words::words_filter(fw, 0, ids, mutation)?),
        None => (leg::DISCARD, gx_prog::filter::Filter::ANY),
    };
    row.casting.push(Casting {
        flags: casting::flag::ADDITIONAL,
        pips: mana,
        alt: Leg {
            kind,
            n: a.n,
            filter,
        },
        ..Default::default()
    });
    Ok(())
}

/// `cost record-paid LEG PROP` (CR 400.7j): the recording leg that makes the
/// engine write the paid object's number as X, named by the paying leg's kind.
pub(super) fn record_leg(kind: u8, prop: u8) -> Leg {
    Leg {
        kind: gx_prog::spell_legs::RECORD_PAID,
        n: u16::from(kind) << 8 | u16::from(prop),
        filter: gx_prog::filter::Filter::ANY,
    }
}
