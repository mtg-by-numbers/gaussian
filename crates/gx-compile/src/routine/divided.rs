//! `gx-compile::routine::divided`: the shares of a divided damage or counters word.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | a run of `Damage { Target(i) or One(Target(i)), Share(j) }` and `AddCounters { One(Target(i)), counter, Share(j) }` of a body, an optional body, an `If` arm or a mode | `BATCH_OPEN`; per effect `TARGET_SHARE rK, #j`, `DEAL_DAMAGE ctx.self, <target i>, rK` or `ADD_COUNTERS <target i>, #<id>, rK`; `BATCH_CLOSE` | 601.2d, 120.2, 122.1, 608.2c, 608.2f |
//!
//! The shares of one word are one simultaneous event, so they sit in one batch, however a
//! target is written and wherever in a list the instruction stands: every list of instructions
//! asks [`step`], and [`check`] refuses a routine with a share outside a batch.
//! `DEAL_DAMAGE` and `ADD_COUNTERS` read their amount when staged, so every
//! share reuses the one register `rK`: N targets need N + 1 registers, and the
//! routine's 8 allow 7 targets (the eighth leaves none for `rK`,
//! `compile:registers`). Trailing non-share effects run after `BATCH_CLOSE`.
//! A legal choice of more than 7 targets is not offered; that is the store's
//! size, not this routine's.

use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value;

use super::{Compiled, Text, counter, damage, resolve_obj};
use crate::filter::Refusal;

/// Whether `e` is a divided share effect this module compiles in the shared batch.
fn is_divided_effect(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Damage {
            to: Recipient::Target(_) | Recipient::Objects(ObjSet::One(ObjRef::Target(_))),
            amount: Value::Share(_),
        } | Effect::AddCounters {
            on: ObjSet::One(ObjRef::Target(_)),
            count: Value::Share(_),
            ..
        }
    )
}

/// Compiles effect `i` of `list` when it is a share: the first of a run of them as the whole
/// run, a later one as nothing more. `None` for any other effect.
pub(super) fn step(
    list: &[Effect],
    i: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    let share = |k: usize| list.get(k).is_some_and(is_divided_effect);
    if !share(i) {
        // Wrong compile (scenario mutant): drops trailing effects after the divided batch.
        return ((0..i).any(share) && crate::toggle::on("divided-trailing-dropped"))
            .then_some(Ok(()));
    }
    if i.checked_sub(1).is_some_and(share) {
        return Some(Ok(()));
    }
    let n = (i..).take_while(|&k| share(k)).count();
    Some(run(list.get(i..i + n).unwrap_or_default(), c, t))
}

/// Compiles the shares `list` as one batch (inside an open one, as part of it).
fn run(list: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant): each share is an event of its own (CR 608.2f).
    let own = !t.batched && !crate::toggle::on("divided-shares-apart");
    let mark = t.next;
    let k = t.reg()?;
    if own {
        t.lines.push("BATCH_OPEN".into());
    }
    for e in list {
        match e {
            Effect::Damage {
                to,
                amount: Value::Share(j),
            } => {
                t.lines.push(format!("TARGET_SHARE r{k}, #{j}"));
                damage::deal("ctx.self", to, &format!("r{k}"), false, c, t)?;
            }
            Effect::AddCounters {
                on: ObjSet::One(ObjRef::Target(i)),
                counter: kind,
                count: Value::Share(j),
            } => {
                let id = counter::of(*kind, t.st)?;
                let target = resolve_obj(ObjRef::Target(*i), t)?;
                // Wrong compile (scenario mutant): puts 1 counter on each chosen target
                // instead of its announced share (CR 601.2d, 122.1).
                let amt = if crate::toggle::on("divided-counters-fixed-one") {
                    "#1".to_owned()
                } else {
                    t.lines.push(format!("TARGET_SHARE r{k}, #{j}"));
                    format!("r{k}")
                };
                t.lines.push(format!("ADD_COUNTERS {target}, #{id}, {amt}"));
            }
            _ => {}
        }
    }
    if own {
        t.lines.push("BATCH_CLOSE".into());
    }
    t.release(mark, c);
    Ok(())
}

/// Refuses a routine that deals or puts a share outside a batch (CR 608.2f): a share no list
/// gave to [`step`] would be an event of its own.
pub(super) fn check(lines: &[String]) -> Result<(), Refusal> {
    let mut open = false;
    for (i, l) in lines.iter().enumerate() {
        match l.as_str() {
            "BATCH_OPEN" => open = true,
            "BATCH_CLOSE" => open = false,
            l if !open
                && l.starts_with("TARGET_SHARE ")
                && lines.get(i + 1).is_some_and(|x| {
                    x.starts_with("DEAL_DAMAGE") || x.starts_with("ADD_COUNTERS")
                })
                && !crate::toggle::on("divided-shares-apart") =>
            {
                return Err("compile:divided share outside its event".into());
            }
            _ => {}
        }
    }
    Ok(())
}
