//! `gx-compile::layout::manatrig`: the checks of a "tapped for mana" trigger
//! row (CR 106.12a, 605.1b, 605.4a).
//!
//! The row hears a mana ability with `{T}` in its cost being activated
//! (605.1b) and the engine runs it at once, with no stack (605.4a), so the
//! shapes that could not be such an ability are refused here: a batch, a
//! once-each-turn limit, a target, and a routine that adds other than the one
//! unit of the mana type the trigger hears — the one shape the mana potential
//! counts (601.2g). Only colourless lowers (106.1b); the trigger index's
//! qualifier carries that type as its number, 5.

use crate::filter::Refusal;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Mana;

/// Whether `ev` is a "tapped for mana" row, refusing the wrappers it cannot
/// have (CR 605.1b): a batch, a limit, a mana type other than colourless.
pub(super) fn marks(ev: &TriggerEvent, batch: bool, nth: Option<u8>) -> Result<bool, Refusal> {
    let TriggerEvent::TappedForMana { produced, .. } = ev else {
        return Ok(false);
    };
    if batch {
        return Err("engine:batch tapped for mana trigger".into());
    }
    if nth.is_some() {
        return Err("engine:tapped for mana trigger limit".into());
    }
    if *produced != Mana::C {
        return Err("engine:tapped for mana kind".into());
    }
    Ok(true)
}

/// The row's routine checks: no X in a trigger (CR 107.3a), and, for a
/// "tapped for mana" row, no target and exactly one unit of the mana type it
/// hears (CR 605.1b).
pub(super) fn row_shape(
    c: &crate::routine::Compiled,
    targets: usize,
    for_mana: bool,
) -> Result<(), Refusal> {
    if c.x {
        return Err("compile:X in a trigger".into());
    }
    if !for_mana {
        return Ok(());
    }
    if targets > 0 || c.adds != [(Mana::C as u8, 1)] {
        return Err("engine:tapped for mana shape".into());
    }
    Ok(())
}

/// The row's `this` byte with its marker (CR 106.12a: what
/// `gx-view::trig_index` keys the row and `gx-core` runs it from), refusing an
/// intervening "if" the at-once path has no state for (CR 603.4, 605.4a).
pub(super) fn finish(this: u8, cond: gx_prog::spell::Cond, for_mana: bool) -> Result<u8, Refusal> {
    if !for_mana {
        return Ok(this);
    }
    if cond.kind != gx_prog::spell::cond::NONE {
        return Err("engine:tapped for mana with an intervening if".into());
    }
    Ok(this | gx_prog::spell::this::FOR_MANA)
}
