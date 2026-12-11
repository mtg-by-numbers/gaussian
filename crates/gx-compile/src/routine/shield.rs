//! `gx-compile::routine::shield`: a damage-prevention shield for the turn
//! (CR 615.1, 615.3).
//!
//! A created shield is one body shield row (07 "Body shield rows",
//! D-M1S-3): `SHIELD recipient, remaining` stages a `ShieldAdd` whose
//! `rider` is this routine's id, and the program serves the row's definition
//! by that id ([`crate::replace::created`]) — kind, combat qualifier, and the
//! source clause. The row names no recipient (`#0`): the definition's
//! affected filter says every recipient, and the shield is "all", so
//! `remaining` is [`SHIELD_ALL`]. CR 615.3: it prevents the damage dealt after
//! it resolves, and the cleanup ends it at end of turn (CR 514.2).

use super::guards::resolve_obj;
use super::{Compiled, Text, each_obj, each_seat, one_obj, seats};
use crate::filter::Refusal;
use gx_ir::effect::Recipient;
use gx_ir::filter::{Filter, ObjRef};
use gx_ir::shield::CreatedShield;
use gx_ir::value::Value;
use gx_prog::op::SHIELD_PLAIN;

/// `remaining` of a shield that prevents all of an amount (07-shield.toml).
pub const SHIELD_ALL: u16 = 0xFFFF;

/// Compiles the shield `x` into `t`: the `SHIELD` op that stages its row.
/// The definition the row is served by is [`crate::replace::created`]'s;
/// `x`'s source clause and combat qualifier live there, not in the routine.
pub(super) fn line(x: &CreatedShield, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // A shield's recipient is its definition's affected filter's (`0`), and
    // its amount is all of the event's. A shield from one target's damage
    // records that target as the row's object (CR 611.2c): the op makes no
    // row when it no longer resolves (CR 608.2b).
    let recipient = match &x.sources {
        Filter::SameObject(o @ ObjRef::Target(_)) => resolve_obj(*o, t)?,
        _ => "#0".to_owned(),
    };
    let idx = c.push_shield(crate::replace::created(x, t.st)?)?;
    t.lines
        .push(format!("SHIELD {recipient}, #{SHIELD_ALL}, #{idx}"));
    Ok(())
}

/// Compiles `Effect::PreventNext { to, amount }` (CR 615.1, 615.7): stages one
/// plain prevention shield row (`SHIELD recipient, #n, #128`) per recipient.
/// Served by `gx-view`'s `shield_def()`, so no created definition is written
/// and it works in spells, activated abilities and triggered abilities alike.
pub(super) fn prevent_next(
    to: &Recipient,
    amount: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Value::Fixed(n) = *amount else {
        return Err("engine:prevent next non-constant".into());
    };
    if n <= 0 {
        return Err("engine:prevent next zero".into());
    }
    let Some(n) = u16::try_from(n).ok().filter(|&v| v < SHIELD_ALL) else {
        return Err("engine:prevent next amount".into());
    };
    let alone = t.batched;
    let op = |o: &str| format!("SHIELD {o}, #{n}, #{SHIELD_PLAIN}");
    match to {
        Recipient::Target(i) if alone => seats::target_arm(*i, t, op)?,
        Recipient::Target(i) => one_obj(ObjRef::Target(*i), alone, false, t, op)?,
        Recipient::Objects(s) => each_obj(s, alone, false, t, c, op)?,
        Recipient::Players(p) => each_seat(p, alone, t, op)?,
        Recipient::Live(_) | Recipient::AttackedBy(_) => {
            return Err("engine:prevent next recipient".into());
        }
    }
    Ok(())
}
