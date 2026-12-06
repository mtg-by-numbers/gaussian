//! `gx-compile::routine::reflexive`: the controller's reflexive trigger after
//! an instruction (CR 603.12): "you may sacrifice another creature. When you
//! do, destroy target creature an opponent controls".
//!
//! The trigger's targets and effects compile as one of the card's trigger
//! rows that is not printed (`layout::granted`, as a delayed trigger's,
//! `routine::delayed_trigger`), and the routine's effect table names it by a
//! `GrantTrigger` part ([`crate::effects::table_with`]), numbered with its
//! `ADD_EFFECT`, `DELAY` and `REFLEX` parts. `REFLEX #(PART | part)`
//! (`gx_prog::delayed::PART`) puts that row's trigger for the controller at
//! once; it goes on the stack the next time a player would receive priority
//! and takes its targets then (CR 603.12, 603.3d). The row's event is never
//! read.
//!
//! The trigger is put only when the instruction right before it was
//! performed:
//!
//! | Instruction | Ops after it | CR |
//! |---|---|---|
//! | a payment (`Pay`, `PayMust`) | the guard on the payment's result register; `REFLEX` | 118.12 |
//! | your choice sacrifice (`Sacrifice { players: One(You), set: Zone, one: true }`) | `COUNT_SET rD, sN, #0` over the set its `MOVE_SET` moved; the guard on `rD`; `REFLEX` | 701.21a |
//!
//! The guard is `JUMP_IF rK, #reflex`, `JUMP #end`, so a dead register puts
//! nothing. "Sacrifice this" is not read: its controller test still holds
//! once the source has left the battlefield, so it does not say whether the
//! sacrifice was done.
//!
//! Refused: a trigger after any instruction but the one right before it
//! (`compile:reflexive index`), after another kind of instruction
//! (`engine:reflexive after <kind>`), or whose body reads the triggering
//! event or a value bound outside it (`compile:reflexive reads outer`: its
//! own routine has neither).

use super::{Compiled, Text, targets};
use crate::filter::{Refusal, Subtypes};
use crate::layout::granted::Granted;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet};
use gx_prog::delayed::PART;

/// Refuses `list` (and every list nested in it) when a reflexive trigger in
/// it is not one this module compiles: it follows the instruction it names,
/// that instruction says whether it was performed, and its body is its own.
pub(super) fn check(list: &[Effect]) -> Result<(), Refusal> {
    let found = crate::walk::all(list)
        .into_iter()
        .filter(|e| matches!(e, Effect::Reflexive { .. }))
        .count();
    if checked(list)? != found {
        return Err("compile:reflexive index".into());
    }
    Ok(())
}

/// Checks the reflexive triggers of `list` and its nested lists, as
/// [`crate::walk::all`] visits them; returns how many it checked.
fn checked(list: &[Effect]) -> Result<usize, Refusal> {
    let mut n = 0;
    for (j, e) in list.iter().enumerate() {
        n += match e {
            Effect::Reflexive { after, body } => {
                let before = j.checked_sub(1).and_then(|i| list.get(i));
                let before = before
                    .filter(|_| usize::from(*after) + 1 == j)
                    .ok_or("compile:reflexive index")?;
                performed(before)?;
                if targets::reads_outer(body) {
                    return Err("compile:reflexive reads outer".into());
                }
                1
            }
            Effect::If {
                then, otherwise, ..
            } => checked(otherwise)? + checked(then)?,
            Effect::May(steps) => checked(steps)?,
            Effect::ChooseOne(arms) => checked(&arms[0])? + checked(&arms[1])?,
            Effect::ChooseAmong(lists) => lists.iter().map(|l| checked(l)).sum::<Result<_, _>>()?,
            Effect::ForEachPlayer(x) => checked(&x.body)?,
            Effect::Modal(m) => m
                .modes
                .iter()
                .map(|(_, l)| checked(l))
                .sum::<Result<_, _>>()?,
            Effect::ModalPick(p) => p
                .modal
                .modes
                .iter()
                .map(|(_, l)| checked(l))
                .sum::<Result<_, _>>()?,
            _ => 0,
        };
    }
    Ok(n)
}

/// Refuses instruction `e` when its performance is not one this module reads.
fn performed(e: &Effect) -> Result<(), Refusal> {
    match e {
        Effect::Pay(_) | Effect::PayMust(_) | Effect::PayPerCounter(..) => Ok(()),
        Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::Zone { .. },
            one: true,
        } => Ok(()),
        _ => {
            let d = format!("{e:?}");
            let kind = d.split([' ', '(', '{']).next().unwrap_or("");
            Err(format!("engine:reflexive after {kind}"))
        }
    }
}

/// Compiles reflexive trigger `body` onto the card's unprinted rows
/// `granted` and returns its index there (the part [`line`] names).
pub(crate) fn row(body: &Body, st: &Subtypes, granted: &mut Vec<Granted>) -> Result<u8, Refusal> {
    // Never read: `REFLEX` puts the row's trigger itself (CR 603.12).
    let event = TriggerEvent::Step {
        step: Step::End,
        players: PlayerSet::One(PlayerRef::You),
    };
    let a = Ability::Triggered {
        event,
        body: body.clone(),
    };
    crate::layout::granted::compile(&a, st, granted)
}

/// Compiles the reflexive trigger of the instruction just compiled (effect
/// `after` of its list, [`check`]) into `t`: the guard on its performance,
/// then `REFLEX`.
pub(super) fn line(
    _after: u8,
    _body: &Body,
    _c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let part = crate::effects::next_part(t)?;
    let last = t.lines.last().map_or("", String::as_str);
    let reg = |s: &str| s.split(',').next().and_then(|n| n.parse::<u8>().ok());
    let done = if let Some(k) = last.strip_prefix("PAY_COST r").and_then(reg) {
        // CR 118.12: the payment's register is 1 when it was paid.
        format!("r{k}")
    } else if let Some(s) = last.strip_prefix("MOVE_SET s").and_then(reg) {
        // CR 701.21a: the set holds what was sacrificed.
        let d = t.reg()?;
        t.lines.push(format!("COUNT_SET r{d}, s{s}, #0"));
        format!("r{d}")
    } else {
        return Err("compile:reflexive index".into());
    };
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"):
    // the trigger is put although nothing was performed.
    let guard = !crate::toggle::on("reflexive-unguarded");
    let at = t.lines.len();
    if guard {
        // A dead register (a source that left) takes neither jump's branch
        // to the trigger: the guard fails closed.
        t.lines.push(format!("JUMP_IF {done}, #{}", at + 2));
        t.lines.push(String::new());
    }
    // Test-only wrong compile: no trigger is put.
    if !crate::toggle::on("reflexive-dropped") {
        let part = u16::try_from(part).map_err(|_| "engine:effect count")?;
        t.lines.push(format!("REFLEX #{}", PART | part));
    }
    if guard {
        t.lines[at + 1] = format!("JUMP #{}", t.lines.len());
    }
    Ok(())
}
