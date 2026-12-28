//! `gx-compile::routine::flow::may::signal`: "you may cast it; if you do, ...;
//! if you don't, ..." (CR 608.2g, 608.2c, 608.2d), `Effect::MayCast`.
//!
//! A pick list over cards (`CAST` with `ONE | MAY`, posed only when a card can be cast, CR
//! 608.2d) or, for the hidden card, `CHOOSE_MAY` then `HIDDEN` told to cast, never to
//! play a land (CR 305.9).
//!
//! Choosing to cast is not casting: a card that cannot be cast is not asked,
//! and a "yes" that casts nothing leaves "if you do" false. So the ops read the
//! player's count of spells cast this turn (`GET_TALLY`, `tally::CASTS`, raised
//! at 601.2i when the cast completes) before and after, and the difference
//! decides: some, and the steps after the cast run; none, and the second list
//! runs. The count is held in a register the `CAST` frame saves and restores.
//!
//! Design: [02-ir-program-filters.md](../../../../../../docs/hld/02-ir-program-filters.md) "Routine compile".

use crate::filter::Refusal;
use crate::routine::flow::{fill, hole};
use crate::routine::hidden::PICK_REG;
use crate::routine::{Compiled, Text};
use gx_ir::effect::Effect;
use gx_prog::spell::tally;

/// Compiles `cast`, a cast the player may turn down, and returns the register that says after it
/// whether they cast something (CR 601.2i). The caller releases the registers.
pub(in crate::routine::flow) fn counted(
    c: &mut Compiled,
    t: &mut Text<'_>,
    cast: impl FnOnce(&mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<u8, Refusal> {
    let before = t.reg()?;
    let after = t.reg()?;
    // With more registers `fit` keeps this one free.
    let few = t.limit != crate::routine::fit::WIDE;
    if few && (before == PICK_REG || after == PICK_REG) {
        return Err("compile:registers".into());
    }
    let tally = |r| format!("GET_TALLY r{r}, ctx.controller, #{}", tally::CASTS);
    t.lines.push(tally(before));
    cast(c, t)?;
    t.lines.push(tally(after));
    t.lines.push(format!("SUB r{after}, r{after}, r{before}"));
    Ok(after)
}

/// Compiles one `MayCast([cast, ..done], declined)`.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::MayCast(arms) = e else {
        return Err("engine:flow".into());
    };
    let [first, declined] = &**arms;
    let Some((cast, done)) = first.split_first() else {
        return Err("engine:may cast".into());
    };
    if t.batched {
        return Err("compile:cast in a batch".into());
    }
    let mark = t.next;
    // Wrong compile (rule-wide scenario mutant `MayForced`): the question is
    // dropped, so a card that can be cast is cast.
    let forced = crate::toggle::on("split-found-choice-skipped");
    let after = counted(c, t, |c, t| match cast {
        Effect::PlayCards(x) => crate::routine::play_shown::may_cast(x, !forced, c, t),
        Effect::PlayHidden { link } if forced => crate::routine::hidden::line(*link, true, t),
        Effect::PlayHidden { link } => {
            let d = t.reg()?;
            t.lines.push(format!("CHOOSE_MAY r{d}, ctx.controller"));
            let skip = hole(t);
            crate::routine::hidden::line(*link, true, t)?;
            let end = t.pc();
            fill(t, skip, format!("JUMP_IF_NOT r{d}, #{end}"));
            Ok(())
        }
        _ => Err("engine:may cast shape".into()),
    })?;
    let no = hole(t);
    t.release(mark, c);
    let found = t.found_live;
    crate::routine::created::lines(done, c, t)?;
    let past = hole(t);
    let at_else = t.pc();
    fill(t, no, format!("JUMP_IF_NOT r{after}, #{at_else}"));
    t.found_live = found;
    crate::routine::created::lines(declined, c, t)?;
    let end = t.pc();
    fill(t, past, format!("JUMP #{end}"));
    Ok(())
}
