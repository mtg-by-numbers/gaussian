//! `gx-compile::routine::divided`: the body of a divided damage or counters word.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Body { divided: Some(_) }` whose leading effects are each `Damage { Target(i), Share(j) }` or `AddCounters { One(Target(i)), counter, Share(j) }` | `BATCH_OPEN`; per effect `TARGET_SHARE rK, #j`, `DEAL_DAMAGE ctx.self, <target i>, rK` or `ADD_COUNTERS <target i>, #<id>, rK`; `BATCH_CLOSE` | 601.2d, 120.2, 122.1, 608.2c |
//!
//! The shares of one word are one simultaneous event, so they sit in one batch.
//! `DEAL_DAMAGE` and `ADD_COUNTERS` read their amount when staged, so every
//! share reuses the one register `rK`: N targets need N + 1 registers, and the
//! routine's 8 allow 7 targets (the eighth leaves none for `rK`,
//! `compile:registers`). Trailing non-share effects run after `BATCH_CLOSE`.
//! A legal choice of more than 7 targets is not offered; that is the store's
//! size, not this routine's.

use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value;

use super::{Compiled, Text, counter, damage, resolve_obj};
use crate::filter::Refusal;

/// Whether `e` is a divided share effect this module compiles in the shared batch.
fn is_divided_effect(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Damage {
            to: Recipient::Target(_),
            amount: Value::Share(_),
        } | Effect::AddCounters {
            on: ObjSet::One(ObjRef::Target(_)),
            count: Value::Share(_),
            ..
        }
    )
}

/// Compiles the leading divided effects of `b` as one batch and returns how
/// many effects were compiled; returns `0` (nothing emitted) when `b` has none.
pub(super) fn run(b: &Body, c: &mut Compiled, t: &mut Text<'_>) -> Result<usize, Refusal> {
    if b.divided.is_none() {
        return Ok(0);
    }
    let n = b
        .effects
        .iter()
        .take_while(|e| is_divided_effect(e))
        .count();
    if n == 0 {
        return Ok(0);
    }
    let mark = t.next;
    let k = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    for e in &b.effects[..n] {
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
                let id = counter::of(*kind)?;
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
    t.lines.push("BATCH_CLOSE".into());
    t.release(mark, c);
    // Wrong compile (scenario mutant): drops trailing effects after the divided batch.
    if n < b.effects.len() && crate::toggle::on("divided-trailing-dropped") {
        return Ok(b.effects.len());
    }
    Ok(n)
}
