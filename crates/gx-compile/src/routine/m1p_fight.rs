//! `gx-compile::routine::m1p_fight`: the M1P-12b lane's compile path, one
//! object fighting another (CR 701.14a, 701.14b, 701.14c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Fight { a, b }` | `SET_OP s4, s4, #0`; `SET_ADD s4, a, #0`; `SET_OP s5, s5, #0`; `SET_ADD s5, b, #0`; `FIGHT_EACH s4, s5` | 701.14a |
//!
//! `FIGHT_EACH` (`gx-core::exec::damage::fight`) pairs the one member of each
//! set: each deals damage equal to its power to the other in one batch
//! (701.14a); a member gone from the battlefield or no longer a creature
//! deals and takes none (701.14b); an object fighting itself is paired with
//! itself and takes twice its power (701.14c). A body whose earlier lines
//! already use `s4` or `s5` refuses `shape:fight sets`.
//!
//! | `Effect::LoseGame(One(You))` | `LOSE_GAME ctx.controller` | 104.3e |
//! | `Effect::ModesUnchosen { this_turn }` | none: [`mode_history`] | 700.2b, 603.3c |
//!
//! "You lose the game" stages the controller's departure (`gx-core::exec::
//! game_end`); any other player set refuses `engine:lose game players`.
//! "Choose one that hasn't been chosen [this turn]" emits no op: the
//! trigger row's `mode_history` ([`mode_history`]) tells the engine to offer
//! only the modes not yet marked on the source, and to mark the one chosen
//! (`gx-core::control::trigger::targets`). It is legal only as the first
//! effect of a triggered ability whose second and last is the modal effect
//! (`engine:modes unchosen` elsewhere).

use crate::filter::Refusal;
use crate::routine::guards::resolve_obj;
use crate::routine::{Text, player};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_prog::spell::mode_history as hist;

/// The M1P-12b lane's compile path for an IR shape it has not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p fight not built".into())
}

/// The trigger row's mode memory (`gx_prog::spell::mode_history`) of a
/// triggered ability's body: `[ModesUnchosen, Modal]` names one, a body with
/// no `ModesUnchosen` none, and any other place of it refuses.
pub(crate) fn mode_history(b: &Body) -> Result<u8, Refusal> {
    let n = crate::walk::all(&b.effects)
        .iter()
        .filter(|e| matches!(e, Effect::ModesUnchosen { .. }))
        .count();
    match (b.effects.as_slice(), n) {
        (_, 0) => Ok(hist::NONE),
        // Scoped wrong compile (CR 700.2b): the restriction is dropped.
        ([Effect::ModesUnchosen { .. }, Effect::Modal(_)], 1)
            if crate::toggle::on("unchosen-modes-forgotten") =>
        {
            Ok(hist::NONE)
        }
        ([Effect::ModesUnchosen { this_turn }, Effect::Modal(_)], 1) => Ok(if *this_turn {
            hist::THIS_TURN
        } else {
            hist::THIS_GAME
        }),
        _ => Err("engine:modes unchosen".into()),
    }
}

/// Compiles `Effect::Fight`, `Effect::LoseGame` and `Effect::ModesUnchosen`.
pub(crate) fn line(e: &Effect, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::LoseGame(PlayerSet::One(PlayerRef::You)) => {
            let you = player(&PlayerRef::You, t)?;
            t.lines.push(format!("LOSE_GAME {you}"));
            return Ok(());
        }
        Effect::LoseGame(_) => return Err("engine:lose game players".into()),
        // Only a trigger body's first effect ([`mode_history`] reads it).
        Effect::ModesUnchosen { .. } if t.trigger && t.lines.len() == t.prologue => {
            return Ok(());
        }
        Effect::ModesUnchosen { .. } => return Err("engine:modes unchosen".into()),
        _ => {}
    }
    let Effect::Fight { a, b } = e else {
        return not_built();
    };
    let used = |l: &String| l.split([' ', ',']).any(|w| w == "s4" || w == "s5");
    if t.lines.iter().any(used) {
        return Err("shape:fight sets".into());
    }
    let (a, b) = (resolve_obj(*a, t)?, resolve_obj(*b, t)?);
    t.lines.push("SET_OP s4, s4, #0".into());
    t.lines.push(format!("SET_ADD s4, {a}, #0"));
    t.lines.push("SET_OP s5, s5, #0".into());
    // Scoped wrong compile (CR 701.14a): the first object fights itself.
    let b = if crate::toggle::on("fight-first-fights-itself") {
        &a
    } else {
        &b
    };
    t.lines.push(format!("SET_ADD s5, {b}, #0"));
    t.lines.push("FIGHT_EACH s4, s5".into());
    Ok(())
}
