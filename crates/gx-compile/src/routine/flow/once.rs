//! `gx-compile::routine::flow::once`: `Effect::MayOnceEachTurn` (CR 603.2h,
//! 608.2d, 400.7): "you may do it, but only once each turn" as the body of a
//! triggered ability. The limit is on the action, not on the trigger.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md) "Routine compile".
//!
//! The row tests the mark as the event occurs (`cond::ONCE_NOT_TAKEN`,
//! `layout::trigger`); the routine tests it again as the ability resolves,
//! before anything is asked, for two such abilities may be on the stack and the
//! first one's yes ends the second's chance:
//!
//! ```text
//! ONCE_TAKEN r, #idx ; JUMP_IF r, end                  taken this turn: nothing happens
//! CHOOSE_MAY r, ctx.controller ; JUMP_IF_NOT r, end    no: nothing is used up
//! ONCE_MARK #idx                                       yes: the action is taken
//! <steps>
//! ```
//!
//! Steps that begin with a payment record after it, on its result (`may::line_once`).
//!
//! A step that cannot happen (no target left, no card) is not asked about, so
//! the mark is never written for it (CR 608.2d, 118.3).

use super::{fill, hole, may};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::effect::Effect;

/// Compiles `MayOnceEachTurn(steps)` for the ability index the routine was
/// compiled for (`Text::once`).
pub(super) fn line(steps: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Some(idx) = t.once else {
        return Err("engine:once each turn outside a face's trigger".into());
    };
    // CR 603.2h: only a cast uses the turn's one up, and a yes may cast nothing.
    if steps.iter().any(casts) {
        return Err("engine:once each turn of a cast".into());
    }
    let mark = t.next;
    let r = t.reg()?;
    t.lines.push(format!("ONCE_TAKEN r{r}, #{idx}"));
    let taken = hole(t);
    t.release(mark, c);
    may::line_once(steps, Some(idx), None, c, t)?;
    let end = t.pc();
    fill(t, taken, format!("JUMP_IF r{r}, #{end}"));
    Ok(())
}

/// Whether `e` is a cast its player may still turn down.
fn casts(e: &Effect) -> bool {
    match e {
        Effect::PlayCards(_) | Effect::PlayHidden { .. } | Effect::MayCast(_) => true,
        Effect::May(v) => v.iter().any(casts),
        _ => false,
    }
}

/// [`crate::routine::compile_trigger`] for the ability at face index `once`,
/// whose body may be the once-each-turn action (CR 603.2h): the index picks
/// the mark (`marks::link::ONCE_TAKEN`).
pub fn compile_trigger_once(
    b: &gx_ir::effect::Body,
    st: &crate::filter::Subtypes,
    became: gx_ir::filter::Zone,
    once: u8,
) -> Result<Compiled, Refusal> {
    crate::routine::compile_tried(
        b,
        st,
        true,
        became,
        crate::routine::Kind {
            once: Some(once),
            ..crate::routine::Kind::default()
        },
    )
}
