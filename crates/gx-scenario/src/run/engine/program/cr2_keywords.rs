//! `gx-scenario::run::engine::program::cr2_keywords`: the `keywords` lane's card-table
//! words compiled for the engine. `scales KIND TIMES` becomes the spell's
//! routine: read the quantity, multiply it, then add the difference back
//! (CR 701.10, 701.11): a continuous effect whose part takes its P/T from
//! registers (`from_regs`; 611.2d) for power and toughness, `ADD_COUNTERS` for
//! counters. Mutations (`mutant::cr2_keywords`) set instead of modify, swap
//! the registers, multiply wrongly or clamp negative values.

mod clash;
mod proliferate;

use super::ability::{ABILITIES, AbilityRow};
use super::{
    Ids, Row, ScenarioProgram, TRIGGER_ROUTINES, TriggerWord, pips, regs_of, routine, words,
};
use crate::dsl::{Def, Where};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_keywords::M;
use gx_prog::filter::{Atom, Filter as ProgFilter, MAX_WORDS, atom, cmp};
use gx_prog::spell::{Cond, Leg, cond, leg};
use gx_state::event::counter::POISON as POISON_ID;
use gx_view::ce::part::{Filter, Op, Part, layer, zone_bit};
use gx_view::sba_cand::counter::PLUS_ONE;

/// The `keywords` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// `scales` kind codes (`dsl::words::cr2_keywords::kind`).
const POWER: u8 = 0;
const TOUGHNESS: u8 = 1;
const COUNTERS: u8 = 3;
const POISON: u8 = 4;
const MANA: u8 = 5;

fn wrong(m: Mutation) -> Option<M> {
    match m {
        Mutation::Cr2Keywords(w) => Some(w),
        _ => None,
    }
}

/// The routine that doubles or triples each type of mana in the caster's pool
/// (CR 701.10f, 701.11): per type, the amount held is read, scaled to the
/// count bits of a mana word, and added as mana of that type. `r3` holds the
/// count factor, `times - 1` shifted into the count bits.
fn mana(times: u8, w: Option<M>) -> String {
    let by = if w == Some(M::ManaAddedTwice) {
        times
    } else {
        times - 1
    };
    let mut t = format!("LOAD r3, #{by}; MUL r3, r3, #256; MUL r3, r3, #256; ");
    // Types W, U, B, R, G, C in pip order; a unit may pay generic (bit 1 of
    // the attribute nibble).
    let types: &[u16] = if w == Some(M::ManaOneTypeOnly) {
        &[3]
    } else {
        &[0, 1, 2, 3, 4, 5]
    };
    for &ty in types {
        let key = if w == Some(M::ManaAddedColourless) {
            5 << 8 | 0x2000
        } else {
            ty << 8 | 0x2000
        };
        t.push_str(&format!(
            "POOL_COUNT r1, ctx.controller, #{ty}; MUL r1, r1, r3; ADD r1, r1, #{key}; \
             ADD_MANA ctx.controller, r1; "
        ));
    }
    t.push_str("RET");
    t
}

/// The routine of def `d`'s `scales` word, as `m` reads it.
fn text(kind: u8, times: u8, m: Mutation) -> String {
    let w = wrong(m);
    let by = match w {
        // Doubled quantity, not the difference: the amount is set (7b) or
        // tripled counters added.
        Some(M::PtSetNotModified) | Some(M::CountersAddedTripled) => times,
        Some(M::TripleAsDouble) if times == 3 => 1,
        _ => times - 1,
    };
    if kind == MANA {
        return mana(times, w);
    }
    if kind >= COUNTERS {
        let (id, tgt) = if kind == POISON {
            (POISON_ID, "r0")
        } else {
            (PLUS_ONE, "r0")
        };
        return format!(
            "COUNT_COUNTERS r1, {tgt}, #{id}; MUL r1, r1, #{by}; \
             ADD_COUNTERS {tgt}, #{id}, r1; RET"
        );
    }
    let zero = match kind {
        POWER => "LOAD r2, #0; ",
        TOUGHNESS => "LOAD r1, #0; ",
        _ => "",
    };
    let clamp = if w == Some(M::ScaledNegativeClamped) {
        "MAX r1, r1, #0; MAX r2, r2, #0; "
    } else {
        ""
    };
    format!(
        "GET r1, r0, #1; GET r2, r0, #2; {zero}{clamp}MUL r1, r1, #{by}; MUL r2, r2, #{by}; \
         ADD_EFFECT #0, r0, #0; RET"
    )
}

/// CR 701.44a: flips an explore routine's +1/+1 counter from the nonland
/// branch to the land branch for both spell and activated-ability routines.
fn mutate_explore_land_counter(d: &Def, row: &mut Row) -> Result<(), String> {
    let rewrite = |t: &str| {
        t.contains("MOVE r1, #1, #0; RET; ADD_COUNTERS r0, #1, #1; CHOOSE_MAY")
            .then(|| {
                t.replace("JUMP_IF_NOT r2, #7;", "JUMP_IF_NOT r2, #8;")
                    .replace(
                        "MOVE r1, #1, #0; RET; ADD_COUNTERS r0, #1, #1; CHOOSE_MAY",
                        "MOVE r1, #1, #0; ADD_COUNTERS r0, #1, #1; RET; CHOOSE_MAY",
                    )
            })
    };
    if let Some(bad) = d.does.as_deref().and_then(rewrite) {
        row.ops = routine(Some(&bad))?;
    }
    for (a, def_a) in row.abilities.iter_mut().zip(&d.activated) {
        if let Some(bad) = rewrite(&def_a.does) {
            a.ops = routine(Some(&bad))?;
        }
    }
    Ok(())
}

/// Compiles `reinforce N MANA` (CR 702.77a, 702.77b) into a hand-scoped
/// ability row on `row`, marked with `gx_compile::cycling::HAND | REINFORCE`.
fn add_reinforce(d: &Def, row: &mut Row) -> Result<(), String> {
    let Some((n, cost)) = &d.cr2_keywords.reinforce else {
        return Ok(());
    };
    let i = row.abilities.len();
    if i >= ABILITIES {
        return Err(format!("at most {ABILITIES} activated abilities"));
    }
    let mut filter = ProgFilter::ANY;
    filter.atoms[0] = Atom {
        kind: atom::SOURCE,
        cmp: cmp::EQ,
        value: 1,
        clauses: 0,
    };
    filter.atoms_n = 1;
    let ops = format!("ADD_COUNTERS r0, #{PLUS_ONE}, #{n}; RET");
    row.abilities.push(AbilityRow {
        cost: pips(cost, false)?,
        targets: vec![words::target(
            crate::dsl::TargetKind::Creature,
            Mutation::None,
        )],
        ops: routine(Some(&ops))?,
        regs: regs_of(Some(&ops)),
        legs: vec![Leg {
            kind: leg::DISCARD,
            n: 1,
            filter: filter.with_reads(),
        }],
        // `gx_compile::cycling::HAND` (1) | `REINFORCE` (0x40) (CR 702.77a, 702.77b).
        zone: 1 | 0x40,
        ..AbilityRow::default()
    });
    row.hand_abilities |= 1 << i;
    Ok(())
}

/// The `keywords` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    if let Some(s) = d.cr2_keywords.scales.first() {
        row.ops = routine(Some(&text(s.kind, s.times, mutation)))?;
    }
    if d.cr2_keywords.clash {
        row.ops = clash::build(wrong(mutation))?;
        // Two set registers: the card named, and the cards put on the bottom.
        row.regs = 2 << 4 | 1;
    }
    if d.cr2_keywords.proliferate {
        let f = words::filter(0, &[], zone_bit::BATTLEFIELD, ids, Mutation::None)?;
        let mut consts = vec![0u32; MAX_WORDS];
        f.encode(&mut consts);
        let word_idx = consts.len();
        consts.push(gx_prog::op::choose_objs::pack(
            0,
            u8::MAX,
            gx_prog::op::choose_objs::COUNTERS,
        ));
        row.consts = consts;
        row.ops = proliferate::build(wrong(mutation), word_idx)?;
        // One set register: the chosen permanents to proliferate.
        row.regs = 1 << 4 | 1;
    }
    if let Some(cost) = &d.cr2_keywords.cycling {
        let i = row.abilities.len();
        if i >= ABILITIES {
            return Err(format!("at most {ABILITIES} activated abilities"));
        }
        let mut filter = ProgFilter::ANY;
        filter.atoms[0] = Atom {
            kind: atom::SOURCE,
            cmp: cmp::EQ,
            value: 1,
            clauses: 0,
        };
        filter.atoms_n = 1;
        row.abilities.push(AbilityRow {
            cost: pips(cost, false)?,
            ops: routine(Some("DRAW ctx.controller, #1; RET"))?,
            regs: regs_of(None),
            legs: vec![Leg {
                kind: leg::DISCARD,
                n: 1,
                filter: filter.with_reads(),
            }],
            // `gx_compile::cycling::HAND` (1) | `CYCLING` (0x80) (CR 702.29a, 702.29c).
            zone: 1 | 0x80,
            ..AbilityRow::default()
        });
        row.hand_abilities |= 1 << i;
    }
    add_reinforce(d, row)?;
    // CR 701.39a: bolster puts counters on the least-toughness creature you
    // control; flip to greatest toughness under `BolsterWrongCreature`.
    if mutation == Mutation::Cr2Keywords(M::BolsterWrongCreature)
        && let Some(t) = d.does.as_deref()
        && t.contains("MIN r1, r1, r2;")
    {
        let bad = t
            .replace("LOAD r1, #999;", "LOAD r1, #0;")
            .replace("MIN r1, r1, r2;", "MAX r1, r1, r2;");
        row.ops = routine(Some(&bad))?;
    }
    // CR 701.41a: support puts a counter on each target; drop the second
    // target's counter under `SupportSkipsOne`.
    if mutation == Mutation::Cr2Keywords(M::SupportSkipsOne) {
        for (a, def_a) in row.abilities.iter_mut().zip(&d.activated) {
            if def_a.does.contains("ADD_COUNTERS r1, #1, #1;") {
                a.ops = routine(Some(&def_a.does.replace("ADD_COUNTERS r1, #1, #1;", "")))?;
            }
        }
    }
    // CR 701.46a: adapt adds counters only when the creature has no +1/+1
    // counters; drop the guard under `AdaptAlways`.
    if mutation == Mutation::Cr2Keywords(M::AdaptAlways) {
        for (a, def_a) in row.abilities.iter_mut().zip(&d.activated) {
            let guard = "COUNT_COUNTERS r1, ctx.self, #1; JUMP_IF r1, #3;";
            if def_a.does.contains(guard) {
                a.ops = routine(Some(&def_a.does.replace(guard, "")))?;
            }
        }
    }
    // CR 701.44a: explore puts a +1/+1 counter on the creature only when a
    // nonland (or no card) is revealed, never when a land is revealed; flip
    // the counter to the land branch under `ExploreLandGetsCounter`.
    if mutation == Mutation::Cr2Keywords(M::ExploreLandGetsCounter) {
        mutate_explore_land_counter(d, row)?;
    }
    // CR 701.50a: connive adds a +1/+1 counter only when a nonland card is
    // discarded; count any discarded card under `ConniveCountsLand`.
    if mutation == Mutation::Cr2Keywords(M::ConniveCountsLand)
        && let Some(t) = d.does.as_deref()
        && t.contains("SUB r5, r3, r4;")
    {
        let bad = t.replace("SUB r5, r3, r4;", "LOAD r5, r3;");
        row.ops = routine(Some(&bad))?;
    }
    // CR 702.33g: the marked target is chosen only when the spell was kicked.
    if d.cr2_keywords.kicked_target.is_some()
        && let Some(t) = row.targets.last_mut()
    {
        t.kicked_only = true;
    }
    echo_entry(d, row);
    suspend_entry(d, row)
}

/// CR 702.62a: a `suspend N MANA` def's time counters and cost
/// (`Program::suspend`).
fn suspend_entry(d: &Def, row: &mut Row) -> Result<(), String> {
    if let Some((n, cost)) = &d.cr2_keywords.suspend {
        row.suspend = Some((*n, pips(cost, false)?));
    }
    Ok(())
}

/// The routine text of an `amass N "NAME"` word (CR 701.47a, 701.47b):
/// 0..2: count your Army creatures (filter `#0`); unless you control one
/// (dropped under `AmassAlwaysCreates`), create token `card`.
/// 3..13: re-count your Armies; if at most one, load it via `FOR_EACH_OBJ`,
/// else let the controller choose one via `CHOOSE_OBJ`, then put `n` +1/+1
/// counters on it (0 under `AmassNoCounters`).
fn amass_text(card: u16, n: u16, w: Option<M>) -> String {
    let skip_create = if w == Some(M::AmassAlwaysCreates) {
        "LOAD r1, #0"
    } else {
        "JUMP_IF r1, #3"
    };
    let count = if w == Some(M::AmassNoCounters) { 0 } else { n };
    format!(
        "COUNT r1, #0; \
         {skip_create}; \
         CREATE_TOKEN r0, #{card}, ctx.controller; \
         COUNT r2, #0; \
         LE r3, r2, #1; \
         JUMP_IF r3, #11; \
         CHOOSE_OBJ r0, #0, ctx.controller; \
         FOR_EACH_IN r1, s0, #10; \
         ADD_COUNTERS r1, #{PLUS_ONE}, #{count}; \
         NEXT #7; \
         RET; \
         FOR_EACH_OBJ r0, #0, #13; \
         ADD_COUNTERS r0, #{PLUS_ONE}, #{count}; \
         RET"
    )
}

/// Compiles every def's `amass N "NAME"` word and binds its token face id.
fn link_amass(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    w: Option<M>,
) -> Result<(), (usize, String)> {
    let army = Where::Subtype("Army".to_owned());
    let mine = Where::YouControl;
    for (i, d) in defs.iter().enumerate() {
        let Some(a) = &d.cr2_keywords.amass else {
            continue;
        };
        let face = p
            .def_of(&a.name)
            .ok_or_else(|| (i, format!("amass {:?} has no def", a.name)))?;
        let card = p
            .token_face(&a.name)
            .ok_or_else(|| (i, "too many defs for amass token faces".to_owned()))?;
        p.bind(card, face).map_err(|e| (i, e))?;
        let wheres: Vec<&Where> = if w == Some(M::AmassCountsOpponentsArmy) {
            vec![&army]
        } else {
            vec![&mine, &army]
        };
        let f = words::filter(
            words::CREATURE,
            &wheres,
            zone_bit::BATTLEFIELD,
            ids,
            Mutation::None,
        )
        .map_err(|e| (i, e))?;
        let mut consts = vec![0u32; MAX_WORDS];
        f.encode(&mut consts);
        let ops = routine(Some(&amass_text(card, a.n, w))).map_err(|e| (i, e))?;
        if let Some(r) = p.rows.get_mut(i) {
            r.consts = consts;
            r.ops = ops;
            r.regs = (1 << 4) | 4;
            r.spell = true;
        }
    }
    Ok(())
}

/// The `keywords` lane's links between rows, after every row is built: the
/// continuous effect of each P/T `scales` word and each `amass` spell's
/// bound token face and Army filter.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    let w = wrong(mutation);
    link_amass(p, defs, ids, w)?;
    link_echo(p, defs, mutation);
    for (i, d) in defs.iter().enumerate() {
        if !d
            .cr2_keywords
            .scales
            .first()
            .is_some_and(|s| s.kind < COUNTERS)
        {
            continue;
        }
        let (lay, op) = if w == Some(M::PtSetNotModified) {
            (layer::L7B, Op::SetPt)
        } else {
            (layer::L7C, Op::ModPt)
        };
        let (pr, tr) = if w == Some(M::PtSwapped) {
            (2, 1)
        } else {
            (1, 2)
        };
        let part = Part {
            ext: 0,
            layer: lay,
            op,
            arg: 0,
            p: pr,
            t: tr,
            from_regs: true,
            cda: false,
            filter: Filter::default(),
        };
        p.effects
            .insert((u16::try_from(i + 1).unwrap_or(u16::MAX), 0), part);
    }
    link_protection(p, defs, ids, w)
}

/// Compiles every def's `protection-from "FILTER"` words (CR 702.16a): the
/// filters `Program::protection_filters` serves, matched in any zone, and
/// the face's `PROTECTION_FILTERED` bit (left clear under
/// `ProtectionFiltersIgnored`, so the filters are never read); a filter that
/// reads the source's entry choice also sets `PROTECTION_CHOSEN`, so a
/// protection check fills the choice before it tests (CR 607.2).
fn link_protection(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    w: Option<M>,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        if d.face.protection_filters.is_empty() {
            continue;
        }
        let fs = d
            .face
            .protection_filters
            .iter()
            .map(|f| words::words_filter(f, 0, ids, Mutation::None))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| (i, e))?;
        let chosen = fs
            .iter()
            .any(|f| f.reads_chosen() && w != Some(M::ProtectionChosenIgnored));
        p.protection_filters.insert(i, fs);
        if w != Some(M::ProtectionFiltersIgnored)
            && let Some(r) = p.rows.get_mut(i)
        {
            r.face.protection |= gx_view::chars::PROTECTION_FILTERED;
            if chosen {
                r.face.protection |= gx_view::chars::PROTECTION_CHOSEN;
            }
        }
    }
    Ok(())
}

/// CR 702.30a: an `echo-due` def's face carries the echo entry flag, so the
/// engine writes its "echo due" mark as it enters and when it changes hands.
fn echo_entry(d: &Def, row: &mut Row) {
    if d.cr2_keywords.echo_due {
        row.entry.flags |= gx_prog::enter::flags::ECHO;
    }
}

/// CR 603.4, 702.30a: each triggered ability of an `echo-due` def tests that
/// its echo is due (`cond::ECHO`), unless `EchoDueIgnored` drops the test.
fn link_echo(p: &mut ScenarioProgram, defs: &[&Def], mutation: Mutation) {
    if mutation == Mutation::Cr2Keywords(M::EchoDueIgnored) {
        return;
    }
    for (i, d) in defs.iter().enumerate() {
        if !d.cr2_keywords.echo_due {
            continue;
        }
        for k in 0..d.triggered.len() {
            let rid = TRIGGER_ROUTINES + (i * ABILITIES + k) as u16;
            p.conds.insert(
                rid,
                Cond {
                    kind: cond::ECHO,
                    ..Cond::NONE
                },
            );
        }
    }
}
