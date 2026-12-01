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
use super::ability::{ABILITIES, TriggerRow};
use super::{Ids, Row, ScenarioProgram, TRIGGER_ROUTINES, TriggerWord, regs_of, routine, words};
use crate::dsl::{Def, Owner};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, seat, this};
use gx_state::event::EventKind;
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

/// The `delayed` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    lasting::row(d, mutation, row)?;
    until::row(d, i, mutation, row)?;
    let mut texts: Vec<(Owner, Vec<String>)> = Vec::new();
    let mut reflexes = 0;
    for (owner, when, does) in &d.cr2_delayed.later {
        let k = row.triggers.len();
        if k >= ABILITIES {
            return Err(format!("at most {ABILITIES} triggered abilities"));
        }
        let id = TRIGGER_ROUTINES + u16::try_from(i * ABILITIES + k).map_err(|e| e.to_string())?;
        row.triggers.push(TriggerRow {
            on: On::Step(NEVER),
            seat: seat::ANY,
            this: this::ANY,
            filter: gx_prog::filter::Filter::ANY,
            ops: routine(Some(&words::text(does, mutation)))?,
            targets: Vec::new(),
            consts: Vec::new(),
            regs: regs_of(Some(does)),
        });
        let inline = |does: &str| does.replace("RET", "");
        let line = match when {
            Some(_) if mutation == Mutation::DelayedRunsAtOnce => inline(does),
            Some(_) if mutation == Mutation::DelayedNeverMade => continue,
            Some(_)
                if mutation == Mutation::AbilityDelayNeverMade
                    && matches!(owner, Owner::Activated(_)) =>
            {
                continue;
            }
            Some(e) => {
                let (kind, qualifier, filter) = event(e).ok_or("a delayed trigger event")?;
                let key = delay_key(kind, qualifier, mutation);
                format!("DELAY #{id}, #{filter}, #{key}")
            }
            None if mutation == Mutation::ReflexiveRunsAtOnce => inline(does),
            None if mutation == Mutation::ReflexiveNeverMade => continue,
            None if mutation == Mutation::ReflexiveOnce && reflexes > 0 => continue,
            None => format!("REFLEX #{id}"),
        };
        reflexes += usize::from(when.is_none());
        match texts.iter_mut().find(|(o, _)| o == owner) {
            Some((_, v)) => v.push(line),
            None => texts.push((*owner, vec![line])),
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
    lasting::link(p, defs, ids, mutation)
}
