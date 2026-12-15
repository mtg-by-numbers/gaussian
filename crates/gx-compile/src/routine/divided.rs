//! `gx-compile::routine::divided`: the body of a divided damage word.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Body { divided: Some(_) }` whose effects are each `Damage { Target(i), Share(j) }` | `BATCH_OPEN`; per effect `TARGET_SHARE rK, #j`, `DEAL_DAMAGE ctx.self, <target i>, rK`; `BATCH_CLOSE` | 601.2d, 120.2, 608.2c |
//!
//! The shares of one word are one simultaneous deal, so they sit in one batch.
//! `DEAL_DAMAGE` reads its amount when it is staged, so every share reuses the
//! one register `rK`: N targets need N + 1 registers, and the routine's 8
//! allow 7 targets (the eighth leaves none for `rK`, `compile:registers`).
//! A legal choice of more than 7 targets is not offered; that is the store's
//! size, not this routine's.

use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::value::Value;

use super::{Compiled, Text, damage};
use crate::filter::Refusal;

/// Whether `b` is a divided word this module compiles: every effect deals the
/// share of a target to a target.
fn pure(b: &Body) -> bool {
    b.divided.is_some()
        && !b.effects.is_empty()
        && b.effects.iter().all(|e| {
            matches!(
                e,
                Effect::Damage {
                    to: Recipient::Target(_),
                    amount: Value::Share(_),
                }
            )
        })
}

/// Compiles the effects of `b` as one batch when it is a pure divided damage
/// word; false (nothing emitted) for any other body.
pub(super) fn run(b: &Body, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    if !pure(b) {
        return Ok(false);
    }
    let mark = t.next;
    let k = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    let res = b.effects.iter().try_for_each(|e| {
        let Effect::Damage {
            to,
            amount: Value::Share(j),
        } = e
        else {
            return Ok(());
        };
        t.lines.push(format!("TARGET_SHARE r{k}, #{j}"));
        damage::deal("ctx.self", to, &format!("r{k}"), false, c, t)
    });
    res?;
    t.lines.push("BATCH_CLOSE".into());
    t.release(mark, c);
    Ok(true)
}
