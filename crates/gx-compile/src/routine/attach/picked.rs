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
use gx_ir::effect::{Body, Effect, TargetKind};

/// Compiles `Effect::ChoosePermanent(player, set)` (CR 608.2c, 608.2d).
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::ChoosePermanent(player, set) = e else {
        return Ok(());
    };
    if c.in_mana_ability() {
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
/// the one pick list with a done is not built for a read pick: refuse it, except
/// for `May([ChoosePermanent(You, _), rest..])` where `try_may_pick` emits one
/// up-to-one pick list with `DONE` and skips `rest` when empty.
pub(in crate::routine) fn asked_first(e: &Effect) -> Result<(), Refusal> {
    if let Effect::May(steps) | Effect::MayOnceEachTurn(steps) = e
        && let [
            Effect::ChoosePermanent(gx_ir::filter::PlayerRef::You, _),
            rest @ ..,
        ] = steps.as_slice()
        && !rest.is_empty()
        && !format!("{rest:?}").contains("ChoosePermanent")
    {
        return Ok(());
    }
    let asked = matches!(
        e,
        Effect::May(_)
            | Effect::MayBy(..)
            | Effect::MayElse(_)
            | Effect::MayByElse(..)
            | Effect::ChooseAmongBy(..)
            | Effect::MayOnceEachTurn(_)
    );
    if asked && format!("{e:?}").contains("ChoosePermanent") {
        return Err("compile:optional pick read later".into());
    }
    Ok(())
}

/// CR 601.2c: a word of any number of targets stands on eight places when a pick beside it keeps
/// it off the run word ([`crate::routine::run_index`]), and would stop at eight targets: refuse it.
pub(in crate::routine) fn past_eight(b: &Body) -> Result<(), Refusal> {
    let full = |k: &TargetKind| matches!(k, TargetKind::UpTo(_, 7));
    let picks = |e: &Effect| matches!(e, Effect::ChoosePermanent(..));
    if b.targets.iter().any(|t| full(&t.kind)) && b.effects.iter().any(picks) {
        return Err("engine:target word past eight beside a choice".into());
    }
    Ok(())
}
