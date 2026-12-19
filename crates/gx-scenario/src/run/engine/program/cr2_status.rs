//! `gx-scenario::run::engine::program::cr2_status`: the `status` lane's card-table
//! words compiled for the engine (suspect, CR 701.60; the Ring tempts you,
//! CR 701.54). `row` runs for every def after the base row is built; `link`
//! once after the base links; `TRIGGERS` maps the lane's `triggered` event
//! words (`dsl::words::cr2_status::TRIGGERS`).

use super::{ABILITIES, Ids, Row, ScenarioProgram, TRIGGER_ROUTINES, TriggerWord, routine, words};
use crate::dsl::{Def, LayerScope, Where};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::core_word::M as W;
use crate::run::engine::mutant::cr2_status::M;
use gx_core::control::combat::require::{
    OBJ_SUSPECT, RING_BEARER, RING_TEMPT_ACT, RING_TEMPT_STEP, SUSPECT,
};
use gx_prog::filter::{MAX_WORDS, cmp, prop};
use gx_prog::spell::{Cond, Leg, On, cond, leg, seat};
use gx_view::ce::part::{Filter, Op, Part, Static, layer, static_cond, zone_bit};
use gx_view::chars::{ch_flag, kw};
use gx_view::sba_cand::ty;

/// Card type bit of a creature.
const CREATURE: u16 = 1 << 3;

/// The `status` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[
    TriggerWord {
        name: "ring-tempts",
        on: |_| (On::RingTempts, seat::YOU),
    },
    // "Whenever you commit a crime" (CR 700.13).
    TriggerWord {
        name: "commits-crime",
        on: |_| (On::CommitsCrime, seat::YOU),
    },
    // "Whenever you face a dilemma" (CR 700.17).
    TriggerWord {
        name: "faces-dilemma",
        on: |_| (On::Dilemma, seat::YOU),
    },
    // "Whenever you expend 4" and "whenever you expend 8" (CR 700.14).
    TriggerWord {
        name: "expend-4",
        on: |_| (On::Expend(4), seat::YOU),
    },
    TriggerWord {
        name: "expend-8",
        on: |_| (On::Expend(8), seat::YOU),
    },
    // A dungeon's room ability (CR 309.4c): the engine pends it when the marker
    // enters the room, so the row is one no event of the game matches (a
    // chapter row, whose number is 0).
    TriggerWord {
        name: "room",
        on: |_| (On::Chapter, seat::ANY),
    },
    // "Whenever you scry", "whenever you surveil", "whenever a creature you
    // control explores", "whenever you amass" (CR 701.22d, 701.25d, 701.44b,
    // 701.47b).
    TriggerWord {
        name: "scries",
        on: |_| (On::Scries, seat::YOU),
    },
    TriggerWord {
        name: "surveils",
        on: |_| (On::Surveils, seat::YOU),
    },
    TriggerWord {
        name: "explores",
        on: |_| (On::Explores, seat::YOU),
    },
    TriggerWord {
        name: "amasses",
        on: |_| (On::Amasses, seat::YOU),
    },
    // "Whenever this permanent becomes tapped" (CR 701.26a, 603.2).
    TriggerWord {
        name: "taps",
        on: |_| (On::Tapped, seat::ANY),
    },
];

/// The `status` lane's part of def `i`'s row.
/// The entry flags the `status` lane's words set: "as this enters, choose a
/// creature type or a colour" (CR 614.1c, 614.12, 607.2). The flag alone
/// makes `act::entering` stage the mark and the `Replace` frame's entry
/// stage pose the choice.
fn entry_flags(d: &Def, mutation: Mutation, row: &mut Row) {
    if mutation == Mutation::Cr2Status(M::EntryChoiceSkipped) {
        return;
    }
    if d.cr2_status.enters_choose_type {
        row.entry.flags |= gx_prog::enter::flags::CHOOSE_TYPE;
    }
    if d.cr2_status.enters_choose_colour {
        row.entry.flags |= gx_prog::enter::flags::CHOOSE_COLOUR;
    }
    if d.cr2_status.transforms_choose_colour {
        row.turn_entry.flags |= gx_prog::enter::flags::CHOOSE_COLOUR;
    }
    // CR 614.12b, 607.2f: a choice between two words with no rules meaning.
    if d.cr2_status.enters_choose_word {
        row.entry.flags |= gx_prog::enter::flags::CHOOSE_WORD;
    }
}

pub(super) fn row(
    d: &Def,
    _i: usize,
    ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    row.rules |= d.cr2_status.suspect || d.cr2_status.ring_tempts;
    entry_flags(d, mutation, row);
    row.ascend = d.cr2_status.ascend;
    if !d.cr2_status.monarch_statics.is_empty()
        && mutation != Mutation::Cr2Status(M::MonarchStaticIgnored)
    {
        let off = usize::from(d.attach.control);
        row.static_conds
            .resize(off + d.statics.list.len(), static_cond::NONE);
        for &idx in &d.cr2_status.monarch_statics {
            if let Some(cell) = row.static_conds.get_mut(off + idx) {
                *cell = static_cond::MONARCH;
            }
        }
    }
    if !d.cr2_status.blessing_statics.is_empty() {
        let off = usize::from(d.attach.control);
        let need = off + d.statics.list.len();
        if row.static_conds.len() < need {
            row.static_conds.resize(need, static_cond::NONE);
        }
        for &idx in &d.cr2_status.blessing_statics {
            if let Some(cell) = row.static_conds.get_mut(off + idx) {
                *cell = static_cond::CITYS_BLESSING;
            }
        }
    }
    dynamic_conds(d, mutation, row);
    life_legs(d, mutation, row);
    if d.cr2_status.suspect && d.effects.list.is_empty() && d.does.is_none() {
        // Duration code 3 (`WHILE_ON_BATTLEFIELD`, CR 701.60a); mutant ends at cleanup (1).
        let until = if mutation == Mutation::Cr2Status(M::SuspectEndsAtEot) {
            1
        } else {
            3
        };
        row.ops = routine(Some(&format!("ADD_EFFECT #0, r0, #{until}; RET")))?;
    } else if d.cr2_status.unsuspect && d.effects.list.is_empty() && d.does.is_none() {
        if mutation == Mutation::Cr2Status(M::UnsuspectIgnored) {
            row.ops = routine(Some("RET"))?;
        } else {
            row.ops = routine(Some(&format!("UNDESIGNATE r0, #{OBJ_SUSPECT}; RET")))?;
        }
    } else if d.cr2_status.ring_tempts && d.effects.list.is_empty() && d.does.is_none() {
        // CR 701.54a, 701.54c, 701.54d: advance Ring emblem, choose a creature
        // you control as Ring-bearer (if any), then emit Act(RING_TEMPTS).
        // `RingTemptNeedsCreature` jumps past Act(RING_TEMPTS) when s0 is empty.
        let empty_pc = if mutation == Mutation::Cr2Status(M::RingTemptNeedsCreature) {
            6
        } else {
            5
        };
        let f = words::filter(CREATURE, &[], 0, ids, Mutation::None)?;
        let at = row.consts.len();
        row.consts.resize(at + MAX_WORDS, 0);
        if let Some(tail) = row.consts.get_mut(at..) {
            f.encode(tail);
        }
        row.regs = (1 << 4) | 2;
        row.ops = routine(Some(&format!(
            "DESIGNATE ctx.controller, #{RING_TEMPT_STEP}, #0; \
             CHOOSE_OBJ r0, #{at}, ctx.controller; \
             FOR_EACH_IN r1, s0, #{empty_pc}; \
             ADD_EFFECT #0, r1, #4; \
             NEXT #2; \
             DESIGNATE ctx.controller, #{RING_TEMPT_ACT}, #0; \
             RET"
        )))?;
    }
    Ok(())
}

/// `activate-only-if-life-over-start N`: the ability's `REQUIRES_CONTROL` leg
/// with the life flag, as `gx-compile` writes `ActCond::LifeAtLeastAboveStart`
/// (CR 602.5, 119.1); `LifeGateIgnored` writes none, and neither does the
/// engine that drops every "activate only if" restriction (`RestrictionDropped`).
fn life_legs(d: &Def, mutation: Mutation, row: &mut Row) {
    if matches!(
        mutation,
        Mutation::LifeGateIgnored | Mutation::RestrictionDropped
    ) {
        return;
    }
    for &(i, n) in &d.cr2_status.life_legs {
        if let Some(a) = row.abilities.get_mut(i) {
            a.legs.push(Leg {
                kind: leg::REQUIRES_CONTROL,
                n: leg::LIFE_ABOVE_START | u16::from(n),
                filter: gx_prog::filter::Filter::ANY,
            });
        }
    }
}

/// The dynamic static conditions of def `d` (CR 611.3a): `while-untapped`
/// (`SOURCE_UNTAPPED`), `while-attacking` (`SOURCE_ATTACKING`),
/// `while-your-turn` (`DURING_YOUR_TURN`, CR 102.1),
/// `while-controls-at-least` (`CONTROLS_AT_LEAST`
/// with its `(type_mask, n)` argument), `while-controls-commander`
/// (`CONTROLS_COMMANDER`), `while-life-at-least` (`LIFE_AT_LEAST` with
/// its `(0, n)` argument, CR 119.1) and `while-life-over-start`
/// (`LIFE_OVER_START` with its `(0, n)` argument, CR 611.3a, 119.1, 103.4),
/// as `mutation` reads them.
/// Whether def `d` gates any static on a dynamic condition.
fn has_dynamic(d: &Def) -> bool {
    let w = &d.cr2_status;
    !(w.untapped_statics.is_empty()
        && w.attacking_statics.is_empty()
        && w.your_turn_statics.is_empty()
        && w.controls_statics.is_empty()
        && w.commander_statics.is_empty()
        && w.life_statics.is_empty()
        && w.start_life_statics.is_empty()
        && w.host_monarch_statics.is_empty()
        && w.host_colour_statics.is_empty()
        && w.source_counter_statics.is_empty()
        && w.source_hurt_statics.is_empty()
        && w.level_band_statics.is_empty()
        && w.linked_statics.is_empty())
}

fn dynamic_conds(d: &Def, mutation: Mutation, row: &mut Row) {
    let w = &d.cr2_status;
    if !has_dynamic(d) {
        return;
    }
    let off = usize::from(d.attach.control);
    let need = off + d.statics.list.len();
    if row.static_conds.len() < need {
        row.static_conds.resize(need, static_cond::NONE);
    }
    row.static_args.resize(row.static_conds.len(), (0, 0));
    let gates = [
        (
            &w.untapped_statics,
            M::UntappedGateIgnored,
            static_cond::SOURCE_UNTAPPED,
        ),
        (
            &w.attacking_statics,
            M::AttackingGateIgnored,
            static_cond::SOURCE_ATTACKING,
        ),
        (
            &w.your_turn_statics,
            M::YourTurnGateIgnored,
            static_cond::DURING_YOUR_TURN,
        ),
    ];
    for (idxs, mutant, code) in gates {
        // The mutant writes the gate as no condition.
        let code = if mutation == Mutation::Cr2Status(mutant) {
            static_cond::NONE
        } else {
            code
        };
        for &idx in idxs {
            if let Some(cell) = row.static_conds.get_mut(off + idx) {
                *cell = code;
            }
        }
    }
    let extra = u8::from(mutation == Mutation::Cr2Status(M::ControlsCountOffByOne));
    for &(idx, mask, n) in &w.controls_statics {
        if let (Some(cell), Some(arg)) = (
            row.static_conds.get_mut(off + idx),
            row.static_args.get_mut(off + idx),
        ) {
            *cell = static_cond::CONTROLS_AT_LEAST;
            *arg = (mask, n.saturating_add(extra));
        }
    }
    // The mutant reads "any creature you control" for "your commander".
    let commander = if mutation == Mutation::Cr2Status(M::CommanderConditionAnyCreature) {
        (static_cond::CONTROLS_AT_LEAST, (CREATURE, 1))
    } else {
        (static_cond::CONTROLS_COMMANDER, (0, 0))
    };
    let life = u8::from(mutation == Mutation::Cr2Status(M::LifeConditionExclusive));
    // The mutant reads the life total alone, dropping the starting-life base
    // (CR 119.1, 103.4).
    let over_start = if mutation == Mutation::Cr2Status(M::LifeOverStartUsesTotal) {
        static_cond::LIFE_AT_LEAST
    } else {
        static_cond::LIFE_OVER_START
    };
    let all = w.commander_statics.iter().map(|&idx| (idx, commander));
    let lives = w.life_statics.iter().map(|&(idx, n)| {
        let cond = (static_cond::LIFE_AT_LEAST, (0, n.saturating_add(life)));
        (idx, cond)
    });
    let starts = w
        .start_life_statics
        .iter()
        .map(|&(idx, n)| (idx, (over_start, (0, n))));
    // The mutant reads the old "some player is the monarch" test (CR 726.5)
    // for the host's controller.
    let hosts = w.host_monarch_statics.iter().map(|&(idx, is)| {
        let code = match (is, mutation == Mutation::HostMonarchReadsAnyMonarch) {
            (_, true) => static_cond::MONARCH,
            (true, false) => static_cond::HOST_CONTROLLER_MONARCH,
            (false, false) => static_cond::HOST_CONTROLLER_NOT_MONARCH,
        };
        (idx, (code, (0, 0)))
    });
    host_colours(d, off, row);
    source_counters(d, off, row);
    source_hurt(d, off, row);
    level_bands(d, off, row);
    // CR 607.2a: the link number is the condition's argument.
    let linked = w
        .linked_statics
        .iter()
        .map(|&(idx, n)| (idx, (static_cond::LINKED_CREATURE_CARD, (0, n))));
    for (idx, (code, a)) in all.chain(lives).chain(starts).chain(hosts).chain(linked) {
        if let (Some(cell), Some(arg)) = (
            row.static_conds.get_mut(off + idx),
            row.static_args.get_mut(off + idx),
        ) {
            *cell = code;
            *arg = a;
        }
    }
}

/// `while-host-colour`: the `HOST_MATCHES` code, with the filter "the
/// signature has the colour" beside it (CR 611.3a, 303.4, 105.1).
fn host_colours(d: &Def, off: usize, row: &mut Row) {
    let w = &d.cr2_status;
    if w.host_colour_statics.is_empty() {
        return;
    }
    row.static_filters.resize(row.static_conds.len(), None);
    for &(idx, bits) in &w.host_colour_statics {
        let lit = u128::from(bits) << gx_prog::filter::sig::COLOURS;
        let mut f = gx_prog::filter::Filter::ANY;
        if let Some(cl) = f.clauses.first_mut() {
            *cl = gx_prog::filter::Clause {
                mask: lit,
                want: lit,
                patch: gx_prog::filter::patch::NONE,
            };
            f.n = 1;
        }
        if let (Some(cell), Some(slot)) = (
            row.static_conds.get_mut(off + idx),
            row.static_filters.get_mut(off + idx),
        ) {
            *cell = static_cond::HOST_MATCHES;
            *slot = Some(f.with_reads());
        }
    }
}

/// `while-source-counters N`: the `SOURCE_MATCHES` code, with the filter "the
/// signature has `n` or more counters of any kind" beside it (CR 611.3a, 122.1).
fn source_counters(d: &Def, off: usize, row: &mut Row) {
    let w = &d.cr2_status;
    if w.source_counter_statics.is_empty() && w.level_band_statics.is_empty() {
        return;
    }
    row.static_filters.resize(row.static_conds.len(), None);
    for &(idx, n) in &w.source_counter_statics {
        let mut f = gx_prog::filter::Filter::ANY;
        if let Some(a) = f.atoms.first_mut() {
            *a = gx_prog::filter::Atom {
                kind: gx_prog::filter::atom::COUNTERS,
                cmp: gx_prog::filter::cmp::GE,
                // The counter-pool id in the low byte: `0xff`, any kind.
                value: (i16::from(n) << 8) | 0xff,
                clauses: 0,
            };
            f.atoms_n = 1;
        }
        if let (Some(cell), Some(slot)) = (
            row.static_conds.get_mut(off + idx),
            row.static_filters.get_mut(off + idx),
        ) {
            *cell = static_cond::SOURCE_MATCHES;
            *slot = Some(f.with_reads());
        }
    }
}

/// `while-source-dealt-damage`: the `SOURCE_MATCHES` code, with the filter "was
/// dealt damage this turn" beside it, a read of the object's this-turn history
/// flag (CR 611.3a, 120.3).
fn source_hurt(d: &Def, off: usize, row: &mut Row) {
    if d.cr2_status.source_hurt_statics.is_empty() {
        return;
    }
    row.static_filters.resize(row.static_conds.len(), None);
    for &idx in &d.cr2_status.source_hurt_statics {
        let mut f = gx_prog::filter::Filter::ANY;
        f.atoms[0] = gx_prog::filter::Atom {
            kind: gx_prog::filter::atom::WAS_DEALT_DAMAGE_THIS_TURN,
            cmp: gx_prog::filter::cmp::EQ,
            value: 1,
            clauses: 0,
        };
        f.atoms_n = 1;
        if let (Some(cell), Some(slot)) = (
            row.static_conds.get_mut(off + idx),
            row.static_filters.get_mut(off + idx),
        ) {
            *cell = static_cond::SOURCE_MATCHES;
            *slot = Some(f.with_reads());
        }
    }
}

/// `while-source-level LO [HI]`: the same gate over the level counters alone,
/// with an upper end when HI is given (CR 711.2a, 711.2b): two counters atoms of
/// one kind, both of which must hold.
fn level_bands(d: &Def, off: usize, row: &mut Row) {
    row.static_filters.resize(row.static_conds.len(), None);
    for &(idx, lo, hi) in &d.cr2_status.level_band_statics {
        let mut f = gx_prog::filter::Filter::ANY;
        let atom = |cmp, n: u8| gx_prog::filter::Atom {
            kind: gx_prog::filter::atom::COUNTERS,
            cmp,
            value: (i16::from(n) << 8) | i16::from(gx_view::sba_cand::counter::LEVEL),
            clauses: 0,
        };
        f.atoms[0] = atom(cmp::GE, lo);
        f.atoms_n = 1;
        if hi != 0 {
            f.atoms[1] = atom(cmp::LE, hi);
            f.atoms_n = 2;
        }
        if let (Some(cell), Some(slot)) = (
            row.static_conds.get_mut(off + idx),
            row.static_filters.get_mut(off + idx),
        ) {
            *cell = static_cond::SOURCE_MATCHES;
            *slot = Some(f.with_reads());
        }
    }
}

/// Appends the 0-part `TEN_PERMANENTS` static row for every `ascend` def
/// unless `mutation` suppresses it (CR 702.131b, 702.131d).
fn link_ascend(p: &mut ScenarioProgram, defs: &[&Def], mutation: Mutation) {
    if matches!(
        mutation,
        Mutation::Cr2Status(M::AscendCheckMissing | M::AscendAfterTriggers)
    ) {
        return;
    }
    for (i, d) in defs.iter().enumerate() {
        if d.cr2_status.ascend
            && let Some(row) = p.rows.get_mut(i)
        {
            row.statics.push(Static {
                routine: 0,
                parts: 0,
                zones: zone_bit::BATTLEFIELD,
            });
            row.static_conds
                .resize(row.statics.len(), static_cond::NONE);
            if let Some(last) = row.static_conds.last_mut() {
                *last = static_cond::TEN_PERMANENTS;
            }
        }
    }
}

/// CR 607.2m, 614.12b: each `anchored N` ability of a def is the trigger it
/// opens, with the source's word choice (`cond::CHOSEN_WORD`) as its
/// trigger-time condition, so only the abilities preceded by the chosen word
/// function (CR 607.2f). A trigger that already carries a condition of its own
/// (`if` on a triggered ability) refuses: an anchored trigger's condition is
/// the word's alone.
fn link_anchors(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    // `ChosenWordShared`: every row takes the value of the lowest word any
    // def's abilities are anchored to, as though one choice served every
    // object (CR 607.2f: each object's own choice does).
    let lowest = defs
        .iter()
        .flat_map(|d| d.cr2_status.anchors.iter().map(|&(_, w)| w))
        .min()
        .unwrap_or(0);
    for (i, d) in defs.iter().enumerate() {
        for &(k, word) in &d.cr2_status.anchors {
            // `AnchorIgnored`: the abilities function whatever the object chose.
            if mutation == Mutation::CoreWord(W::AnchorIgnored) {
                continue;
            }
            let value = if mutation == Mutation::CoreWord(W::ChosenWordShared) {
                lowest
            } else {
                word
            };
            let trig_rid = TRIGGER_ROUTINES + (i * ABILITIES + k) as u16;
            if p.conds.contains_key(&trig_rid) {
                return Err((
                    i,
                    format!("anchored {word}: the trigger already has a condition"),
                ));
            }
            p.conds.insert(
                trig_rid,
                Cond {
                    kind: cond::CHOSEN_WORD,
                    value: i16::from(value),
                    ..Cond::NONE
                },
            );
        }
    }
    Ok(())
}

/// The trigger-time test of `if-opponent-more-life`, `if-opponent-more` and
/// `if-highest-mana-value` (CR 603.4), as `gx-compile` writes it, on every
/// triggered ability of the def: `OPP_MORE_LIFE`, `OPP_MORE_COUNT` (the filter
/// read with each seat as "you") or `HIGHEST_OF` (the greatest mana value).
/// `InterveningOnResolveOnly` writes none; the lane's wrong engines swap the
/// kind for one that never holds (`VersusNeverHolds`), for the controller's
/// own count (`OppCountReadsController`), or the set a controller's own
/// objects only (`HighestOnlyYours`).
fn link_versus(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    if mutation == Mutation::InterveningOnResolveOnly {
        return Ok(());
    }
    for (i, d) in defs.iter().enumerate() {
        let w = &d.cr2_status;
        let (kind, fw, value) = if w.opp_more_life {
            (cond::OPP_MORE_LIFE, None, 0)
        } else if let Some(f) = &w.opp_more {
            (cond::OPP_MORE_COUNT, Some(f), 0)
        } else if let Some(f) = &w.highest {
            (cond::HIGHEST_OF, Some(f), i16::from(prop::MANA_VALUE))
        } else {
            continue;
        };
        let filter = match fw {
            Some(f) => {
                let mut ws: Vec<&Where> = f.wheres.iter().collect();
                if mutation == Mutation::HighestOnlyYours {
                    ws.push(&Where::YouControl);
                }
                words::filter(f.types, &ws, zone_bit::BATTLEFIELD, ids, mutation)
                    .map_err(|e| (i, e))?
            }
            None => gx_prog::filter::Filter::ANY,
        };
        let c = match (mutation, kind) {
            (Mutation::VersusNeverHolds, _) => Cond {
                kind: cond::LIFE,
                cmp: cmp::LT,
                value: i16::MIN,
                ..Cond::NONE
            },
            (Mutation::OppCountReadsController, cond::OPP_MORE_COUNT) => Cond {
                kind: cond::COUNT,
                filter,
                cmp: cmp::GT,
                value: 0,
            },
            _ => Cond {
                kind,
                filter,
                cmp: 0,
                value,
            },
        };
        for k in 0..d.triggered.len() {
            let rid = TRIGGER_ROUTINES + (i * ABILITIES + k) as u16;
            if p.conds.insert(rid, c).is_some() {
                return Err((i, "the trigger already has a condition".into()));
            }
        }
    }
    Ok(())
}

/// A layer part of the `status` lane: no `ext`, `t` 0, no regs, not a CDA.
fn part(layer: u8, op: Op, arg: u64, p: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

/// The `status` lane's links between rows, after every row is built.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    link_ascend(p, defs, mutation);
    link_anchors(p, defs, mutation)?;
    link_versus(p, defs, ids, mutation)?;
    let any_filter = Filter::default();
    for (i, d) in defs.iter().enumerate() {
        let rid = u16::try_from(i + 1).unwrap_or(u16::MAX);
        if d.cr2_status.if_ring_bearer && mutation != Mutation::Cr2Status(M::RingBearerCondIgnored)
        {
            for k in 0..d.triggered.len() {
                let trig_rid = TRIGGER_ROUTINES + (i * ABILITIES + k) as u16;
                p.conds.insert(
                    trig_rid,
                    Cond {
                        kind: cond::RING_BEARER,
                        ..Cond::NONE
                    },
                );
            }
        }
        if d.cr2_status.ring_tempts {
            // Part 0 (layer 4): Ring-bearer is legendary (CR 701.54c level 1).
            p.effects.insert(
                (rid, 0),
                part(
                    layer::L4,
                    Op::AddTypes,
                    if mutation == Mutation::Cr2Status(M::RingNoLegendary) {
                        0
                    } else {
                        u64::from(ty::LEGENDARY) << 16
                    },
                    RING_BEARER,
                    any_filter,
                ),
            );
            // Part 1 (rules): marks the Ring-bearer for combat blockability (CR 701.54c).
            p.effects.insert(
                (rid, 1),
                part(layer::RULES, Op::Rule, 0, RING_BEARER, any_filter),
            );
        }
        if !d.cr2_status.suspect {
            continue;
        }
        let at = d.effects.list.len()
            + d.cr2_layers
                .list
                .iter()
                .filter(|l| matches!(l.scope, LayerScope::Effect(_)))
                .count();
        let at = u8::try_from(at).map_err(|_| (i, "too many effect parts".to_string()))?;
        // Part 0 (layer 6): menace (CR 701.60c).
        p.effects.insert(
            (rid, at),
            part(
                layer::L6,
                Op::AddKeywords,
                if mutation == Mutation::Cr2Status(M::SuspectNoMenace) {
                    0
                } else {
                    kw::MENACE
                },
                SUSPECT,
                any_filter,
            ),
        );
        // Part 1 (rules): can't block (CR 701.60c).
        p.effects.insert(
            (rid, at + 1),
            part(
                layer::RULES,
                Op::Rule,
                if mutation == Mutation::Cr2Status(M::SuspectCanBlock) {
                    0
                } else {
                    u64::from(ch_flag::CANT_BLOCK >> ch_flag::RULE_SHIFT)
                },
                SUSPECT,
                any_filter,
            ),
        );
    }
    Ok(())
}
