//! `gx-compile::routine::choose_type`: "choose a creature type" as the
//! ability resolves (CR 608.2d, 205.3m; `Effect::ChooseCreatureType`).
//!
//! | Effect | Ops | CR |
//! |---|---|---|
//! | `ChooseCreatureType` | `CHOOSE_VALUE rD, #CHOICE_TYPE, ctx.controller` | 608.2d, 205.3m, 607.2 |
//!
//! The engine poses one decision listing every creature type of the program
//! and keeps the answer on the resolving spell or ability as its chosen type
//! (`gx-core::control::choose::chosen`), so every later filter of the routine
//! with the `CHOSEN_TYPE` atom (`Filter::ChosenType`) reads it. `rD` receives
//! the subtype id; nothing reads it.

use super::Text;
use crate::filter::Refusal;

/// Emits the choice (module docs).
pub(super) fn line(t: &mut Text<'_>) -> Result<(), Refusal> {
    let d = t.reg()?;
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, ctx.controller",
        gx_prog::op::CHOICE_TYPE
    ));
    Ok(())
}
