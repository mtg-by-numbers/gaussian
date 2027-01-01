//! `gx-compile::routine::exchange`: an exchange of control of two permanents (CR 701.12b),
//! or of a life total with another or with the size of a creature (CR 701.12c, 701.12g).
//!
//! | IR | Lines |
//! |---|---|
//! | `Effect::ExchangeControl(a, b)` | `EXCHANGE_CONTROL a, b`, which does nothing unless both are on the battlefield under different players (CR 701.12a) |
//! | `Effect::ExchangeLife(a, Life(b))` | `EXCHANGE_LIFE a, b`: nothing unless both can be done (CR 701.12a) |
//! | `Effect::ExchangeLife(a, Power(o))`, or `Toughness` | `GET l, a, #LIFE`, `EXCHANGE_LIFE a, o, #how`, whose register says whether it was done, then `ADD_EFFECT` of the size `l`, with no end (CR 613.4b) |
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text};
use crate::effects::{EffectPart, INDEFINITE, X_REGS, next_part, set_size};
use crate::filter::Refusal;
use gx_ir::effect::{Effect, LifeFor};
use gx_ir::filter::{ObjRef, PlayerRef};
use gx_prog::filter::prop;
use gx_prog::op::life_for;

/// Compiles the exchange of the two objects of `pair`.
pub(super) fn line((a, b): (ObjRef, ObjRef), t: &mut Text<'_>) -> Result<(), Refusal> {
    let first = super::guards::resolve_obj(a, t)?;
    let second = super::guards::resolve_obj(b, t)?;
    // Wrong compile (CR 701.12b): nothing is exchanged.
    if crate::toggle::on("exchange-control-dropped") {
        return Ok(());
    }
    t.lines.push(format!("EXCHANGE_CONTROL {first}, {second}"));
    Ok(())
}

/// Compiles the exchange of the life total of `p` with `with`.
pub(super) fn life(
    p: &PlayerRef,
    with: &LifeFor,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // The totals are read as the batch begins (CR 119.5).
    if t.batched {
        return Err("engine:exchange of life in a batch".into());
    }
    let seat = super::player(p, t)?;
    let (o, toughness) = match with {
        LifeFor::Life(q) => {
            let other = super::player(q, t)?;
            t.lines.push(format!("EXCHANGE_LIFE {seat}, {other}"));
            return Ok(());
        }
        LifeFor::Power(o) => (*o, false),
        LifeFor::Toughness(o) => (*o, true),
    };
    let (rp, rt) = X_REGS;
    let o = super::guards::resolve_obj(o, t)?;
    let (total, done) = (t.reg()?, t.reg()?);
    if t.held(c) > rp || t.next > rp {
        return Err("engine:effect X registers".into());
    }
    t.lines
        .push(format!("GET r{total}, {seat}, #{}", prop::LIFE));
    // Wrong compile (`LifeSizeSwapped`): the other of the two sizes.
    let reads = toughness != crate::toggle::on("exchange-size-swapped");
    let how = life_for::pack(done, reads);
    t.lines.push(format!("EXCHANGE_LIFE {seat}, {o}, #{how}"));
    let part = next_part(t)?;
    let at = super::flow::hole(t);
    let size = if toughness { rt } else { rp };
    t.lines.push(format!("LOAD r{size}, r{total}"));
    t.lines
        .push(format!("ADD_EFFECT #{part}, {o}, #{INDEFINITE}"));
    let after = t.pc();
    let skip = if crate::toggle::on("exchange-size-kept") {
        format!("JUMP #{after}") // Wrong compile (`LifeSizeKept`): the size is never set.
    } else if crate::toggle::on("exchange-size-unasked") {
        format!("JUMP #{}", at + 1) // Wrong compile (`LifeSizeUnasked`): it is always set.
    } else {
        format!("JUMP_IF_NOT r{done}, #{after}")
    };
    super::flow::fill(t, at, skip);
    c.regs = c.regs.max(rt + 1);
    Ok(())
}

/// The part of the effect that an exchange with the size of a creature makes, `None` for any other effect.
pub(crate) fn part(e: &Effect) -> Option<Result<EffectPart, Refusal>> {
    match e {
        Effect::ExchangeLife(_, LifeFor::Power(_)) => Some(set_size((true, false))),
        Effect::ExchangeLife(_, LifeFor::Toughness(_)) => Some(set_size((false, true))),
        _ => None,
    }
}
