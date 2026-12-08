//! `gx-scenario::run::engine::program::cr2_delayed`: the `delayed` lane's card-table
//! words compiled for the engine (CR 603.7, 603.12). `row` runs for every
//! def after the base row is built.
//!
//! `delayed EVENT "ASM"` and `reflexive "ASM"` each add a hidden triggered
//! row to the def, listening to a step no game reaches, so only `DELAY` and
//! `REFLEX` ever use it: its routine id (`TRIGGER_ROUTINES + row * 8 + i`)
//! is what the op names. The spell's routine gets the op after its own ops:
//! `DELAY #routine, #filter, #key` (the key packs the step's qualifier and
//! "once", `gx-core::exec::delay`) or `REFLEX #routine`.

mod lasting;
mod until;

use super::super::mutant::Mutation;
use super::ability::{ABILITIES, ABILITY_ROUTINES, TriggerRow};
use super::{Ids, Row, ScenarioProgram, TRIGGER_ROUTINES, TriggerWord, regs_of, routine, words};
use crate::dsl::{Def, Later, Owner};
use gx_prog::delayed;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, seat};
use gx_state::event::EventKind;
use gx_view::ce::part::{Filter as PartFilter, Op as PartOp, Part};
use gx_view::trig_index::filter;

/// The `delayed` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// The step no turn has: a hidden row listens to it, so nothing triggers it.
const NEVER: u8 = 250;

/// The step numbers of the step words.
const UPKEEP: u8 = 1;
const END: u8 = 10;

/// The (event kind, qualifier, subject filter) of a delayed trigger's event
/// word: a step's qualifier is its number plus one (`trig_index`).
fn event(word: &str) -> Option<(EventKind, u8, u16)> {
    let step = |n: u8, f: u16| (EventKind::StepBegin, n + 1, f);
    Some(match word {
        "end" => step(END, 0),
        "your-end" => step(END, filter::YOUR_SEAT),
        "upkeep" => step(UPKEEP, 0),
        "your-upkeep" => step(UPKEEP, filter::YOUR_SEAT),
        "your-gain-life" => (EventKind::GainLife, 0, filter::YOUR_SEAT),
        _ => return None,
    })
}

/// The program trigger row's `(On, seat)` for a held delayed trigger's event word.
fn program_event(word: &str) -> Option<(On, u8)> {
    Some(match word {
        "end" => (On::Step(END), seat::ANY),
        "your-end" => (On::Step(END), seat::YOU),
        "upkeep" => (On::Step(UPKEEP), seat::ANY),
        "your-upkeep" => (On::Step(UPKEEP), seat::YOU),
        "your-gain-life" => (On::GainLife, seat::YOU),
        _ => return None,
    })
}

/// Raises `regs`'s high nibble (set-register count) to hold at least `need`.
fn ensure_sets(regs: &mut u8, need: u8) {
    let cur = *regs >> 4;
    if cur < need {
        *regs = (need << 4) | (*regs & 0x0F).max(1);
    }
}

/// `ops` (a routine with its terminator) with `text` after its own ops: the
/// def's ops lose their terminator and closing `RET`, so a jump to that
/// `RET` lands on the new ops.
fn splice(ops: &mut Vec<Op>, text: &[String], empty: bool) -> Result<(), String> {
    let mut body = std::mem::take(ops);
    body.pop();
    if empty {
        body.clear();
    }
    let ret = routine(Some("RET"))?;
    if body.last() == ret.first() {
        body.pop();
    }
    let mut lines = text.to_vec();
    lines.push("RET".to_string());
    body.extend(routine(Some(&lines.join("; ")))?);
    *ops = body;
    Ok(())
}

/// Compiles one `delayed ... hold sN "ASM"` entry into `row.granted` and
/// returns its `DELAY` line (or `None` when a mutation drops the creation).
fn compile_held(
    later: &Later,
    set_reg: u8,
    part: usize,
    consts: Vec<u32>,
    mutation: Mutation,
    row: &mut Row,
) -> Result<Option<String>, String> {
    let e = later
        .event
        .as_deref()
        .ok_or("delayed hold needs an event")?;
    let (on, seat) = program_event(e).ok_or("a delayed trigger event")?;
    let does = later.does.as_str();
    row.granted.push(TriggerRow {
        on,
        seat,
        ops: routine(Some(&words::text(does, mutation)))?,
        consts,
        regs: regs_of(Some(does)),
        ..TriggerRow::default()
    });
    match later.owner {
        Owner::Spell => ensure_sets(&mut row.regs, set_reg + 1),
        Owner::Activated(idx) => {
            if let Some(a) = row.abilities.get_mut(idx) {
                ensure_sets(&mut a.regs, set_reg + 1);
            }
        }
        Owner::Triggered(idx) => {
            if let Some(t) = row.triggers.get_mut(idx) {
                ensure_sets(&mut t.regs, set_reg + 1);
            }
        }
    }
    if mutation == Mutation::DelayedRunsAtOnce {
        return Ok(Some(does.replace("RET", "")));
    }
    if mutation == Mutation::DelayedNeverMade
        || (mutation == Mutation::AbilityDelayNeverMade
            && matches!(later.owner, Owner::Activated(_)))
    {
        return Ok(None);
    }
    let once = if mutation == Mutation::DelayedFiresEveryTime {
        0
    } else {
        delayed::ONCE
    };
    let key = delayed::held(set_reg) | once;
    Ok(Some(format!(
        "DELAY #{part}, #{}, #{key}",
        delayed::PROGRAM
    )))
}

/// Compiles one non-held `delayed` or `reflexive` entry into `row.triggers`
/// and returns its spliced op line (`None` when a mutation skips it).
fn compile_plain(
    later: &Later,
    i: usize,
    reflexes: usize,
    consts: Vec<u32>,
    mutation: Mutation,
    row: &mut Row,
) -> Result<Option<String>, String> {
    let does = later.does.as_str();
    let k = row.triggers.len();
    let id = TRIGGER_ROUTINES + u16::try_from(i * ABILITIES + k).map_err(|e| e.to_string())?;
    row.triggers.push(TriggerRow {
        on: On::Step(NEVER),
        ops: routine(Some(&words::text(does, mutation)))?,
        consts,
        regs: regs_of(Some(does)),
        ..TriggerRow::default()
    });
    let line = match later.event.as_deref() {
        Some(_) if mutation == Mutation::DelayedRunsAtOnce => does.replace("RET", ""),
        Some(_) if mutation == Mutation::DelayedNeverMade => return Ok(None),
        Some(_)
            if mutation == Mutation::AbilityDelayNeverMade
                && matches!(later.owner, Owner::Activated(_)) =>
        {
            return Ok(None);
        }
        Some(e) => {
            let (kind, qualifier, filter) = event(e).ok_or("a delayed trigger event")?;
            let key = delay_key(kind, qualifier, mutation);
            format!("DELAY #{id}, #{filter}, #{key}")
        }
        None if mutation == Mutation::ReflexiveRunsAtOnce => does.replace("RET", ""),
        None if mutation == Mutation::ReflexiveNeverMade => return Ok(None),
        None if mutation == Mutation::ReflexiveOnce && reflexes > 0 => return Ok(None),
        None => format!("REFLEX #{id}"),
    };
    Ok(Some(line))
}

/// The `delayed` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    i: usize,
    ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    lasting::row(d, mutation, row)?;
    until::row(d, i, mutation, row)?;
    let mut texts: Vec<(Owner, Vec<String>)> = Vec::new();
    let mut reflexes = 0;
    let mut held_k = 0usize;
    let base_part = d.effects.list.len() + d.cr2_delayed.lasting.len();
    for later in &d.cr2_delayed.later {
        let consts = words::pool(Vec::new(), &later.filters, ids, mutation)?;
        if row.triggers.len() + row.granted.len() >= ABILITIES {
            return Err(format!("at most {ABILITIES} triggered abilities"));
        }
        let line = match later.hold {
            Some(set_reg) => {
                let part = base_part + held_k;
                held_k += 1;
                compile_held(later, set_reg, part, consts, mutation, row)?
            }
            None => compile_plain(later, i, reflexes, consts, mutation, row)?,
        };
        reflexes += usize::from(later.event.is_none());
        let Some(line) = line else { continue };
        match texts.iter_mut().find(|(o, _)| *o == later.owner) {
            Some((_, v)) => v.push(line),
            None => texts.push((later.owner, vec![line])),
        }
    }
    for (owner, text) in &texts {
        match *owner {
            Owner::Spell if mutation == Mutation::DelayedMadeFirst => {
                // CR 603.7a broken: the trigger exists before the spell's own ops.
                let own = std::mem::take(&mut row.ops);
                row.ops = routine(Some(&format!("{}; RET", text.join("; "))))?;
                row.ops.pop();
                if d.does.is_some() {
                    row.ops.pop();
                    row.ops.extend(own);
                }
            }
            Owner::Spell => splice(&mut row.ops, text, d.does.is_none())?,
            Owner::Activated(k) => {
                let a = row
                    .abilities
                    .get_mut(k)
                    .ok_or("no such activated ability")?;
                splice(&mut a.ops, text, false)?;
            }
            Owner::Triggered(k) => {
                let t = row.triggers.get_mut(k).ok_or("no such triggered ability")?;
                splice(&mut t.ops, text, false)?;
            }
        }
    }
    Ok(())
}

/// A `DELAY` key (CR 603.7): the event kind in bits 0 to 6, "once" in bit 7
/// and the qualifier in bits 8 to 15 (`gx-core::exec::delay`).
fn delay_key(kind: EventKind, qualifier: u8, mutation: Mutation) -> u32 {
    // CR 603.7b broken: the record is not once-only.
    let once = u32::from(mutation != Mutation::DelayedFiresEveryTime) << 7;
    u32::from(qualifier) << 8 | once | kind as u32
}

/// The `delayed` lane's links between rows, after every row is built.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    lasting::link(p, defs, ids, mutation)?;
    for (i, d) in defs.iter().enumerate() {
        let base_part = d.effects.list.len() + d.cr2_delayed.lasting.len();
        let own = p.rows.get(i).map_or(0, |r| r.triggers.len());
        let granted_base = d.granted_triggers.len();
        let mut held_k = 0usize;
        for later in &d.cr2_delayed.later {
            if later.hold.is_none() {
                continue;
            }
            let trig_idx = own + granted_base + held_k;
            let trig_routine = u16::try_from(i * ABILITIES + trig_idx)
                .ok()
                .and_then(|k| TRIGGER_ROUTINES.checked_add(k))
                .ok_or((i, "delayed hold: routine overflow".to_string()))?;
            let owner_routine = match later.owner {
                Owner::Spell => u16::try_from(i + 1).ok(),
                Owner::Activated(k) => u16::try_from(i * ABILITIES + k)
                    .ok()
                    .and_then(|r| ABILITY_ROUTINES.checked_add(r)),
                Owner::Triggered(k) => u16::try_from(i * ABILITIES + k)
                    .ok()
                    .and_then(|r| TRIGGER_ROUTINES.checked_add(r)),
            }
            .ok_or((i, "delayed hold: owner routine overflow".to_string()))?;
            let part = u8::try_from(base_part + held_k)
                .map_err(|_| (i, "delayed hold: part overflow".to_string()))?;
            held_k += 1;
            p.effects.insert(
                (owner_routine, part),
                Part {
                    layer: 0,
                    op: PartOp::GrantTrigger,
                    arg: u64::from(trig_routine),
                    ext: 0,
                    p: 0,
                    t: 0,
                    from_regs: false,
                    cda: false,
                    filter: PartFilter::default(),
                },
            );
        }
    }
    Ok(())
}
