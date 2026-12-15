//! `gx-compile::routine::flow::may::signal`: "you may cast it; if you do, ...;
//! if you don't, ..." (CR 608.2g, 608.2c, 608.2d), `Effect::MayCast`.
//!
//! A pick list over cards (`CAST` with `ONE | MAY`, posed only when a card can be cast, CR
//! 608.2d) or, for the hidden card, `CHOOSE_MAY` then `HIDDEN`.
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
use crate::routine::{Compiled, Text};
use gx_ir::effect::Effect;
use gx_prog::spell::tally;

/// The register a `CAST` pick is delivered into (`begin_cast::PICK_REG`): never
/// the count's.
const PICK_REG: u8 = 7;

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
    let before = t.reg()?;
    let after = t.reg()?;
    if before == PICK_REG || after == PICK_REG {
        return Err("compile:registers".into());
    }
    t.lines.push(format!(
        "GET_TALLY r{before}, ctx.controller, #{}",
        tally::CASTS
    ));
    // Wrong compile (rule-wide scenario mutant `MayForced`): the question is
    // dropped, so a card that can be cast is cast.
    let forced = crate::toggle::on("split-found-choice-skipped");
    let skip = match cast {
        Effect::PlayCards(x) => {
            crate::routine::reveal_top::may_cast(x, !forced, c, t)?;
            None
        }
        Effect::PlayHidden { link } if forced => {
            crate::routine::hidden::line(*link, c, t)?;
            None
        }
        Effect::PlayHidden { link } => {
            let d = t.reg()?;
            t.lines.push(format!("CHOOSE_MAY r{d}, ctx.controller"));
            let skip = hole(t);
            crate::routine::hidden::line(*link, c, t)?;
            Some((skip, d))
        }
        _ => return Err("engine:may cast shape".into()),
    };
    if let Some((at, d)) = skip {
        let end = t.pc();
        fill(t, at, format!("JUMP_IF_NOT r{d}, #{end}"));
    }
    t.lines.push(format!(
        "GET_TALLY r{after}, ctx.controller, #{}",
        tally::CASTS
    ));
    t.lines.push(format!("SUB r{after}, r{after}, r{before}"));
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
