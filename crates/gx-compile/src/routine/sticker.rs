//! `gx-compile::routine::sticker`: putting a sticker on an object.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PutSticker { who, on, kinds }` | per object `o`: `LOAD rS, o`; `CHOOSE_STICKER rS, who, #kinds`; `CHOOSE_STICKER rP, o, rS`; `PUT_STICKER o, rS, rP` | 123.3, 123.6b |
//! | the same with `vowels` | then `LOAD rV, rS`; `COUNT_STICKERS rV, who, #vowels`, kept as that bound value | 123.6 |
//! | `NameStickers(m, o)`, `StickerTotal(p, who)` | `COUNT_STICKERS d, o, #measure` | 123.6, 123.8, 608.2h |
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Compiled, Text, each_obj, player};
use crate::filter::Refusal;
use gx_ir::arith::{Expr, NameStickers};
use gx_ir::effect::{Effect, PutSticker};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, Prop};
use gx_prog::sticker::Measure;

/// `Effect::PutSticker`.
pub(super) fn put(x: &PutSticker, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    kept(x, c, t, |_| String::new())?;
    // The vowels are read for the rest of the body.
    if x.vowels.is_none() {
        t.next = mark;
    }
    Ok(())
}

/// Whether `e` puts one sticker on one object, so that "when you do" can follow it (CR 603.12).
pub(super) fn is(e: &Effect) -> bool {
    matches!(e, Effect::PutSticker(x) if matches!(x.on, ObjSet::One(_)))
}

/// The put `x` before a reflexive trigger: a register says that it was put, and the vowels are the amount that the
/// body of the trigger reads (CR 603.12).
pub(super) fn followed(x: &PutSticker, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let done = t.reg()?;
    t.lines.push(format!("LOAD r{done}, #0"));
    // One more than the sticker, which can be the first of all; dead when none could be put.
    let v = kept(x, c, t, |s| format!("ADD r{done}, r{s}, #1"))?;
    t.done = Some(done);
    t.carry = x.vowels.and(Some(v));
    Ok(())
}

/// The put `x`, with the line `then` makes of the sticker's register after it; the register of the sticker's vowels,
/// 0 when the object is gone, still taken.
fn kept(
    x: &PutSticker,
    c: &mut Compiled,
    t: &mut Text<'_>,
    then: impl Fn(u8) -> String,
) -> Result<u8, Refusal> {
    if t.batched {
        return Err("engine:a sticker in a batch".into());
    }
    let who = player(&x.who, t)?;
    let (v, s, p, kinds) = (t.reg()?, t.reg()?, t.reg()?, x.kinds);
    if x.vowels.is_some() {
        t.lines.push(format!("LOAD r{v}, #0"));
    }
    each_obj::each_obj_ops(&x.on, (true, false, false), t, c, |o, lines| {
        lines.push(format!("LOAD r{s}, {o}"));
        lines.push(format!("CHOOSE_STICKER r{s}, {who}, #{kinds}"));
        lines.push(format!("CHOOSE_STICKER r{p}, {o}, r{s}"));
        lines.push(format!("PUT_STICKER {o}, r{s}, r{p}"));
        lines.extend(Some(then(s)).filter(|l| !l.is_empty()));
        if x.vowels.is_some() {
            let vowels = Measure::Vowels.code();
            lines.push(format!("LOAD r{v}, r{s}"));
            lines.push(format!("COUNT_STICKERS r{v}, {who}, #{vowels}"));
        }
    })?;
    if let Some(id) = x.vowels {
        t.bound_values.push((id, v));
    }
    c.regs = c.regs.max(t.next);
    t.next = s;
    Ok(v)
}

/// A number of what is on stickers.
pub(super) fn number(x: &Expr, t: &mut Text<'_>) -> Result<String, Refusal> {
    match x {
        Expr::NameStickers(m, o) => count(*m, *o, t),
        Expr::StickerTotal(p, who) => total(*p, who, t),
        _ => Err("compile:sticker number".into()),
    }
}

/// `Expr::NameStickers`: of the source alone, live or as it last was (CR 608.2h).
fn count(m: NameStickers, o: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    if o != ObjRef::Source {
        return Err("engine:stickers on another object".into());
    }
    measured("ctx.self", measure(m), t)
}

/// What a count of name stickers counts.
pub(crate) fn measure(m: NameStickers) -> Measure {
    match m {
        NameStickers::All => Measure::Names,
        NameStickers::Longer(n) => Measure::NamesOver(n),
        NameStickers::Shorter(n) => Measure::NamesUnder(n),
        NameStickers::Letter(c) => Measure::Letter(c.wrapping_sub(b'A')),
    }
}

/// `Expr::StickerTotal`.
fn total(p: Prop, who: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    let what = match p {
        Prop::Power => Measure::Power,
        Prop::Toughness => Measure::Toughness,
        _ => return Err("compile:sticker total".into()),
    };
    let who = player(who, t)?;
    measured(&who, what, t)
}

fn measured(of: &str, what: Measure, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = t.reg()?;
    t.lines
        .push(format!("COUNT_STICKERS r{d}, {of}, #{}", what.code()));
    Ok(format!("r{d}"))
}
