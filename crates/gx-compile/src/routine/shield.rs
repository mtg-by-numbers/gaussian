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
use super::{Compiled, Text, each_obj, each_seat, filter_ref_regs, one_obj, sacrifice, seats};
use crate::filter::Refusal;
use gx_ir::effect::Recipient;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet};
use gx_ir::shield::CreatedShield;
use gx_ir::value::Value;
use gx_prog::op::{SHIELD_ONCE_SOURCE, SHIELD_ONCE_SOURCE_ANY, SHIELD_PLAIN};

/// `remaining` of a shield that prevents all of an amount (07-shield.toml).
pub const SHIELD_ALL: u16 = 0xFFFF;

/// Count word `CHOOSE_OBJS` reads for a source-of-damage choice
/// (`gx_core::control::choose::mixed::SOURCE_WORD = 0xFE`, CR 120.7, 609.7a).
const SOURCE_WORD: u32 = 0xFE << 8;

/// Compiles the shield `x` into `t`: the `SHIELD` op that stages its row.
/// The definition the row is served by is [`crate::replace::created`]'s;
/// `x`'s source clause and combat qualifier live there, not in the routine.
pub(super) fn line(x: &CreatedShield, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // A shield's recipient is its definition's affected filter's (`0`), and
    // its amount is all of the event's. A shield from one target's damage
    // records that target as the row's object (CR 611.2c): the op makes no
    // row when it no longer resolves (CR 608.2b).
    let recipient = match &x.sources {
        Filter::SameObject(o @ (ObjRef::Target(_) | ObjRef::Source)) => resolve_obj(*o, t)?,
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

/// Compiles `Effect::PreventNextFromChosenSource { sources, to }` (CR 120.7,
/// 608.2d, 609.7a, 615.1, 615.6, 615.7, 615.8): poses a single-pick damage
/// source choice (`CHOOSE_OBJS` with `SOURCE_WORD` across battlefield, stack,
/// and command zone) into `s0`, then stages one `ONCE` plain shield row for the
/// chosen source (`SHIELD_ONCE_SOURCE` for a fixed recipient,
/// `SHIELD_ONCE_SOURCE_ANY` for any recipient).
pub(super) fn prevent_next_from_chosen_source(
    sources: &Filter,
    to: Option<&Recipient>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:prevent next from chosen source in a mana ability".into());
    }
    if t.batched {
        return Err("engine:prevent next from chosen source in a batch".into());
    }
    if sacrifice::free_set(t, "prevent next from chosen source")? != 0 {
        return Err("engine:prevent next from chosen source beside a set register".into());
    }
    let f = filter_ref_regs(c, sources, t)?;
    let k = t.reg()?;
    let mask = t.reg()?;
    let o = t.reg()?;
    t.lines
        .push(format!("ADD r{k}, ctx.controller, #{SOURCE_WORD}"));
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    let head = t.pc();
    t.lines.push(String::new());
    let op = |rec: &str| format!("SHIELD {rec}, r{o}, #{SHIELD_ONCE_SOURCE}");
    match to {
        None => {
            t.lines
                .push(format!("SHIELD #0, r{o}, #{SHIELD_ONCE_SOURCE_ANY}"));
        }
        Some(Recipient::Target(i)) => one_obj(ObjRef::Target(*i), false, false, t, op)?,
        Some(Recipient::Objects(ObjSet::One(oref))) => one_obj(*oref, false, false, t, op)?,
        Some(Recipient::Players(PlayerSet::One(p))) => {
            each_seat(&PlayerSet::One(*p), false, t, op)?;
        }
        Some(_) => return Err("engine:prevent next from chosen source recipient".into()),
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    Ok(())
}
