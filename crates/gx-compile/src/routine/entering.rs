//! `gx-compile::routine::entering`: an effect that says what the objects a put makes are, on them as
//! they enter (CR 611.2e, 614.12).
//!
//! | IR | Ops |
//! |---|---|
//! | a put onto the battlefield, then `Continuous`es over the `ObjSet::Entering` of it | `BATCH_OPEN`; for each object `PUT_ONTO_BATTLEFIELD r, ..` and one `ADD_EFFECT #part, r, #0` for each effect; `BATCH_CLOSE` |
//! | a put with counters, then `AddCounters` over the `ObjSet::Entering` of it | the same, one `ADD_COUNTERS r, #(id \| ENTERING), #n` for each (CR 122.6) |
//! | tokens made, then `AddCounters` over the `ObjSet::Entering` of them | the same behind each creation (CR 111.1, 122.6) |
//! | a put onto the battlefield, then `EntersWhen`s | the same, with `DESIGNATE r, #ENTERS_WHEN, #filter` and `ADD_COUNTERS r, #(id \| ENTERING), n` for each |
//! | tokens made, then a `Continuous` for a time over them, which may name a seat | the same, `LOAD` of the seat before its `ADD_EFFECT` |
//! | the same, a `Continuous` under "if it's [this]" of the object the put makes | the same, with `DESIGNATE r, #ENTERS_WHEN, #filter` before its `ADD_EFFECT` |
//!
//! The put and the effects are one batch, so what replaces or watches the entry meets the objects
//! as they are said to be. Each object has a record of its own: a move that something replaces
//! leaves a record of an object that never was, which the engine does not make. An effect over
//! `ObjSet::Created` ("becomes", "gains") stays an instruction after the put.
//!
//! Design: [05-ops-and-programs.md](../../../../docs/hld/05-ops-and-programs.md).

use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Counter, Effect, Recipient};
use gx_ir::enter::EntersWhen;
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::enter::{DESIGNATE_ENTERS_WHEN, ENTERS_WHEN_TAPPED};

use super::put_counter::flag;
use super::{Compiled, Text};
use crate::filter::Refusal;

/// What the put before it says of the object it makes.
#[derive(Clone)]
pub(super) enum Enters {
    /// The effect of this part is on it, for this duration (`ADD_EFFECT`'s code), with the seat its rule
    /// names loaded before by this line.
    Has(usize, u16, Option<String>),
    /// So many counters more, of the kind with this id, are on it: the count operand (CR 122.6).
    Counters(u16, String),
    /// If it passes a filter as it enters: the `DESIGNATE` id and filter constant, and the counters
    /// (id and count operand) it then has.
    When((u16, String), Vec<(u16, String)>),
    /// The effect of this part is on it if it passes the filter constant as it enters.
    HasWhen(String, usize),
}

/// The counters `e` puts on the objects a put makes as they enter.
fn counters(e: &Effect) -> Option<(Counter, &Value)> {
    match e {
        Effect::AddCounters {
            on: ObjSet::Entering(_),
            counter,
            count,
        } => Some((*counter, count)),
        _ => None,
    }
}

/// The effect of `e` when it is over the objects a put makes as they enter, and what the entering
/// permanent must be for it to apply (CR 608.2c, 611.2e, 614.12).
fn over(e: &Effect) -> Option<(&Continuous, Option<&Filter>)> {
    match e {
        Effect::Continuous(x) if matches!(x.on, Recipient::Objects(ObjSet::Entering(_))) => {
            Some((x, None))
        }
        Effect::If {
            cond: Cond::Is(ObjRef::Returned(_) | ObjRef::TargetBecame(_), test),
            then,
            otherwise,
        } if otherwise.is_empty() && asks_what_it_is(test) => match then.as_slice() {
            [Effect::Continuous(x)] if matches!(x.on, Recipient::Objects(ObjSet::Entering(_))) => {
                Some((x, Some(test)))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether effect `i` of `list` is on what an earlier one makes as it enters: compiled with that one.
pub(super) fn follows(list: &[Effect], i: usize) -> bool {
    i > 0
        && (list.get(i)).is_some_and(|e| {
            over(e).is_some() || counters(e).is_some() || matches!(e, Effect::EntersWhen(_))
        })
}

/// Whether a filter asks only what an object is, which [`Effect::EntersWhen`] can read of one that is
/// not on the battlefield yet (CR 614.12).
fn asks_what_it_is(f: &Filter) -> bool {
    match f {
        Filter::Type(_) | Filter::Subtype(_) => true,
        Filter::HasFamily(k) => *k == gx_ir::filter::KeywordFamily::HasX,
        _ => false,
    }
}

/// Leaves "if it's [this], it enters [so]" for the put compiled next: its numbers are read before it.
fn when(w: &EntersWhen, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !asks_what_it_is(&w.test) {
        return Err("engine:enters when filter".into());
    }
    let mut counters = Vec::new();
    for (k, n) in &w.counters {
        counters.push((
            u16::from(super::counter::of(*k, t.st)?),
            super::amount(n, c, t)?,
        ));
    }
    let tapped = if w.tapped { ENTERS_WHEN_TAPPED } else { 0 };
    let f = super::filter_ref(c, &w.test, t)?;
    c.regs = c.regs.max(t.next);
    let id = u16::from(DESIGNATE_ENTERS_WHEN) | tapped;
    t.entering.push(Enters::When((id, f), counters));
    Ok(())
}

/// Leaves the effects on what effect `i` of `list` makes for the put that is compiled next.
pub(super) fn leave(
    list: &[Effect],
    i: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mut k = 0;
    for e in list.iter().skip(i + 1) {
        if let Effect::EntersWhen(w) = e {
            when(w, c, t)?;
            continue;
        }
        // The number is what it is before the put: what enters is not among the counted (CR 608.2h).
        if let Some((kind, n)) = counters(e) {
            let id = u16::from(super::counter::of(kind, t.st)?) | flag::ENTERING;
            let n = super::amount(n, c, t)?;
            c.regs = c.regs.max(t.next);
            t.entering.push(Enters::Counters(id, n));
            continue;
        }
        let Some((x, test)) = over(e) else {
            break;
        };
        let part = crate::effects::next_part(t)? + k * crate::effects::SLOT;
        k += 1;
        if part >= crate::effects::MAX_EFFECTS * crate::effects::SLOT {
            return Err("engine:effect count".into());
        }
        let has = match test {
            Some(_) if x.duration != Duration::Indefinite || crate::effects::loads(x)? => {
                return Err("engine:entering effect registers".into());
            }
            Some(f) => Enters::HasWhen(super::filter_ref(c, f, t)?, part),
            None => {
                let (dur, seat) = crate::effects::entering(x, c, t)?;
                Enters::Has(part, dur, seat)
            }
        };
        t.entering.push(has);
    }
    Ok(())
}

/// The effects [`leave`] left, for the put that carries them.
pub(super) fn take(t: &mut Text<'_>) -> Vec<Enters> {
    core::mem::take(&mut t.entering)
}

/// Puts the effects `enter` on the object the put before left in `o`.
pub(super) fn with(enter: &[Enters], o: &str, lines: &mut Vec<String>) {
    if crate::toggle::on("created-effect-skipped") {
        return;
    }
    let dst = if crate::toggle::on("returned-object-is-the-old-one") {
        "ctx.self"
    } else {
        o
    };
    // What is behind a gate is what follows it, so what every object has goes first.
    let (first, gated): (Vec<_>, Vec<_>) = enter
        .iter()
        .partition(|e| matches!(e, Enters::Has(..) | Enters::Counters(..)));
    let has = |part: &usize, dur: &u16| format!("ADD_EFFECT #{part}, {dst}, #{dur}");
    for e in first.into_iter().chain(gated) {
        match e {
            Enters::Has(part, dur, seat) => {
                lines.extend(seat.clone());
                lines.push(has(part, dur));
            }
            Enters::Counters(id, n) => lines.push(format!("ADD_COUNTERS {dst}, #{id}, {n}")),
            Enters::HasWhen(f, part) => {
                if !crate::toggle::on("entering-if-creature-ignored") {
                    lines.push(format!("DESIGNATE {o}, #{DESIGNATE_ENTERS_WHEN}, {f}"));
                }
                lines.push(has(part, &crate::effects::INDEFINITE));
            }
            Enters::When((id, f), counters) => {
                lines.push(format!("DESIGNATE {o}, #{id}, {f}"));
                let puts = counters.iter();
                lines.extend(
                    puts.map(|(k, n)| format!("ADD_COUNTERS {o}, #{}, {n}", k | flag::ENTERING)),
                );
            }
        }
    }
}

/// Refuses when the instruction compiled after [`leave`] was no put that takes the effects.
pub(super) fn taken(t: &Text<'_>) -> Result<(), Refusal> {
    if t.entering.is_empty() {
        Ok(())
    } else {
        Err("compile:entering objects without their put".into())
    }
}
