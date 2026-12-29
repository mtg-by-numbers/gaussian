//! `gx-compile::routine::sticker`: putting a sticker on an object.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PutSticker { who, on, kinds }` | per object `o`: `LOAD rS, o`; `CHOOSE_STICKER rS, who, #kinds`; `CHOOSE_STICKER rP, o, rS`; `PUT_STICKER o, rS, rP` | 123.3, 123.6b |
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Compiled, Text, each_obj, player};
use crate::filter::Refusal;
use gx_ir::effect::PutSticker;

/// `Effect::PutSticker`.
pub(super) fn put(x: &PutSticker, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:a sticker in a batch".into());
    }
    let mark = t.next;
    let who = player(&x.who, t)?;
    let (s, p, kinds) = (t.reg()?, t.reg()?, x.kinds);
    each_obj::each_obj_ops(&x.on, (true, false, false), t, c, |o, lines| {
        lines.push(format!("LOAD r{s}, {o}"));
        lines.push(format!("CHOOSE_STICKER r{s}, {who}, #{kinds}"));
        lines.push(format!("CHOOSE_STICKER r{p}, {o}, r{s}"));
        lines.push(format!("PUT_STICKER {o}, r{s}, r{p}"));
    })?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}
