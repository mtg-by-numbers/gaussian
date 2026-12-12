//! `gx-compile::routine::copy_spell`: `Effect::CopySpell` as routine ops
//! (CR 707.10, 707.10c, 112.2).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `CopySpell { spell, controller, times: n, retarget: true }` | `COPY_STACK_OBJECT rD, <spell>, <seat>`, `n` times, each into its own `rD` | 707.10, 707.10c |
//!
//! `<spell>` is the register of the target, or `ctx.self` for the resolving
//! spell or ability itself (still on the stack while it resolves, CR 608.2n);
//! `<seat>` is the copy's controller, who chooses its new targets (CR 707.10c).
//! The op makes no copy of an object that has left the stack, and a seat that
//! has left the game makes none (CR 608.2b, 800.4a); the routine goes on. A
//! copy is put on the stack, never cast, so the op counts no cast (CR 707.10).
//!
//! Refusals: `engine:copy spell in a mana ability`, `engine:copy spell in a
//! batch`, `engine:copy spell from a trigger` (a trigger of the spell itself
//! copies it as it last existed once it left the stack, CR 608.2h, 707.10; the
//! op would make none) and `engine:copy spell in a loop` (the op flushes and suspends for
//! a replacement choice and for the new targets, so it cannot sit in an open
//! batch or a loop's body), `engine:copy spell same targets` (`retarget:
//! false` waits for the op's flag), `engine:copy spell times` (not a constant)
//! and `compile:registers`.

use super::guards::resolve_obj;
use super::{Compiled, Text, player};
use crate::filter::Refusal;
use gx_ir::effect::CopySpell;
use gx_ir::filter::{ObjRef, PlayerRef};
use gx_ir::value::Value;

/// Compiles `Effect::CopySpell` into `t`.
pub(super) fn line(x: &CopySpell, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:copy spell in a mana ability".into());
    }
    if t.batched {
        return Err("engine:copy spell in a batch".into());
    }
    if !t.bound.is_empty() {
        return Err("engine:copy spell in a loop".into());
    }
    if !x.retarget {
        return Err("engine:copy spell same targets".into());
    }
    // An ordinary, granted, delayed or reflexive trigger: the spell may be gone.
    if t.trigger && x.spell == ObjRef::Source {
        return Err("engine:copy spell from a trigger".into());
    }
    let Value::Fixed(n @ 1..=3) = x.times else {
        return Err("engine:copy spell times".into());
    };
    // Scoped wrong compile (CR 707.10): the copy is never made.
    if crate::toggle::on("spell-copy-lost") {
        return Ok(());
    }
    let spell = resolve_obj(x.spell, t)?;
    // Scoped wrong compile (CR 707.10, 112.2): the spell's controller is the
    // copy's, not the player the card names.
    let who = if crate::toggle::on("copy-spell-for-the-caster") {
        player(&PlayerRef::You, t)?
    } else {
        player(&x.controller, t)?
    };
    for _ in 0..n {
        let d = t.reg()?;
        t.lines
            .push(format!("COPY_STACK_OBJECT r{d}, {spell}, {who}"));
    }
    Ok(())
}
