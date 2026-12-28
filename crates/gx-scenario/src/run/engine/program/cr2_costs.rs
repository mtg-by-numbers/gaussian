//! `gx-scenario::run::engine::program::cr2_costs`: the `costs` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_costs::TRIGGERS`).

mod mutants;

use super::pips::pips;
use super::{ABILITIES, Ids, Row, ScenarioProgram, TRIGGER_ROUTINES, TriggerWord, words};
use crate::dsl::{Def, FilterWords, Where};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_costs::M;
use gx_prog::casting::{self, Casting};
use gx_prog::costmod::{self, CostMod};
use gx_prog::filter::cmp;
use gx_prog::side::{self, CAST_PARTS, CastExtra};
use gx_prog::spell::{Cond, GENERIC, Leg, ModePick, Pips, cond, leg};
use gx_view::ce::part::zone_bit;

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
        let flags = u16::from(x.scope)
            | if x.increase {
                costmod::flag::INCREASE
            } else {
                0
            }
            | if x.coloured_only {
                costmod::flag::COLOURED_ONLY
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
            per_type: 0,
            grant: 0,
            pips: pips(&x.pips, false)?,
            filter,
            counted: gx_prog::filter::Filter::ANY,
            nth: 0,
            tally: 0,
        });
    }
    row.gift = w.gift;
    push_casting(d, ids, mutation, row)?;
    if let Some((min, max)) = w.modes_pick {
        row.mode_pick = ModePick {
            min,
            max,
            by: Default::default(),
            surcharge: pips(w.surcharge.as_deref().unwrap_or(""), false)?,
            budget: w.mode_budget,
        };
        let costs: Result<Vec<_>, _> = w.mode_costs.iter().map(|m| pips(m, false)).collect();
        let same = w.mode_same.iter().fold(0u32, |a, &m| a | 1 << m);
        row.mode_extra = (w.mode_weights.clone(), costs?, same);
    }
    if w.modes_another {
        row.mode_chooser = gx_prog::spell::mode_chooser::ANOTHER;
    }
    if let Mutation::Cr2Costs(m) = mutation {
        mutants::mutants(m, d, row)?;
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
            // CR 702.34a, 118.3: the life beside the mana, as the front lowers it.
            alt: w.alt_life.map_or(casting::Casting::NONE.alt, |n| Leg {
                kind: leg::LIFE,
                n,
                ..casting::Casting::NONE.alt
            }),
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
    if w.delve {
        row.casting.push(Casting {
            flags: casting::flag::DELVE,
            pips: [0, 0, 0, 0, 0, 0, 0, 1],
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

/// `Program::mode_chooser` of spell routine `routine`: its `modes-chosen-by`
/// (CR 700.2e).
pub(super) fn mode_chooser(p: &ScenarioProgram, routine: u16) -> u8 {
    let row = usize::from(routine)
        .checked_sub(1)
        .filter(|&r| r < super::BAND_ROWS);
    row.and_then(|r| p.rows.get(r))
        .map_or(0, |r| r.mode_chooser)
}

/// The row of spell routine `routine`'s mode extras (weights, own costs and
/// repeat marks; CR 107.18, 700.2h, 700.2d).
pub(super) fn mode_extra(p: &ScenarioProgram, routine: u16) -> Option<&(Vec<u8>, Vec<Pips>, u32)> {
    let row = usize::from(routine)
        .checked_sub(1)
        .filter(|&r| r < super::BAND_ROWS)?;
    p.rows.get(row).map(|r| &r.mode_extra)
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
            // its controller controls a permanent with subtype `id`, the
            // condition beside the record.
            let named = Where::Subtype(name.clone());
            let mut who = vec![&Where::YouControl];
            // CR 601.3 broken: a permanent of any subtype satisfies the condition.
            if mutation != Mutation::Cr2Costs(M::YardCastIgnoresCondition) {
                who.push(&named);
            }
            let filter =
                words::filter(0, &who, zone_bit::BATTLEFIELD, ids, mutation).map_err(|e| (i, e))?;
            let row = p
                .rows
                .get_mut(i)
                .ok_or_else(|| (i, "no row for the def".to_string()))?;
            let key = side::key(i as u16, 0, row.casting.len() as u8);
            row.casting.push(Casting {
                yard_own: true,
                ..Default::default()
            });
            let cond = Cond {
                kind: cond::COUNT,
                filter,
                cmp: cmp::GE,
                value: 1,
            };
            p.cast_extra.insert(
                key,
                CastExtra {
                    cond,
                    amount: None,
                    parts: [None; CAST_PARTS],
                },
            );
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
            // CR 702.33f: a kicker index masks the test to its kick bit.
            let value = w
                .if_kicked_with
                .map_or(0, |n| gx_prog::casting::kick::bit(usize::from(n)) as i16);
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
    Ok(())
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

/// One total test (CR 602.5b): leg kind `kind` of
/// `gx_prog::spell_legs::REQUIRES_*`, `n`, and the filter, never paid.
pub(super) fn requires_total(
    kind: u8,
    n: u16,
    fw: &FilterWords,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Leg, String> {
    Ok(Leg {
        kind,
        n,
        filter: words::words_filter(fw, 0, ids, m)?,
    })
}

/// `cost untap-this` (CR 107.6): the `{Q}` leg.
pub(super) fn untap_leg() -> Leg {
    Leg {
        kind: gx_prog::spell_legs::UNTAP_SELF,
        n: 1,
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
