//! `gx-compile::routine::picked`: `Effect::ChoosePermanent`, one permanent a player
//! picks that later instructions of the body read as `ObjRef::Picked`.
//!
//! | Effect | Ops | CR |
//! |---|---|---|
//! | `ChoosePermanent(player, set)` | `LOAD rP, #0`; `CHOOSE_OBJS m, f, seat+count word` (one pick list, exactly one if the set has one); `FOR_EACH_IN rP, sK, #next` (no `NEXT`: `rP` holds the pick, or stays 0 when there is none) | 608.2c, 608.2d |
//!
//! `rP` is pinned (`Text::picked`) while the body runs, so a later `DEAL_DAMAGE`
//! or `GET` of the pick reads it.

use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::effect::Effect;

/// Compiles `Effect::ChoosePermanent(player, set)` (CR 608.2c, 608.2d).
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::ChoosePermanent(player, set) = e else {
        return Ok(());
    };
    if !c.adds.is_empty() {
        return Err("engine:choose one in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose one in a batch".into());
    }
    let reg = t.reg()?;
    t.lines.push(format!("LOAD r{reg}, #0"));
    let set_reg = super::pick(set, player, (1, 1), c, t)?;
    let next = t.pc() + 1;
    t.lines
        .push(format!("FOR_EACH_IN r{reg}, s{set_reg}, #{next}"));
    t.picked.push(reg);
    Ok(())
}

/// CR 608.2d: a pick inside "you may" would be a yes or no and then a pick, which
/// the one pick list with a done is not built for a read pick: refuse it.
pub(in crate::routine) fn asked_first(e: &Effect) -> Result<(), Refusal> {
    let asked = matches!(
        e,
        Effect::May(_)
            | Effect::MayBy(..)
            | Effect::MayElse(_)
            | Effect::MayByElse(..)
            | Effect::MayOnceEachTurn(_)
    );
    if asked && format!("{e:?}").contains("ChoosePermanent") {
        return Err("compile:optional pick read later".into());
    }
    Ok(())
}
