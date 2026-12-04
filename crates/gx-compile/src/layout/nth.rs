//! `gx-compile::layout::nth`: the trigger-time condition of "the Nth time this
//! turn" (CR 603.2), kept out of `layout.rs` so that file stays under the line
//! cap as the trigger events grow.

use crate::filter::{Refusal, Subtypes};
use crate::routine;
use gx_ir::effect::Body;
use gx_prog::spell::{self, On};

/// The trigger-time condition of "the Nth time this turn" (CR 603.2): the
/// seat's tally of the event, `gx_prog::spell::tally_nth`. A draw counts one
/// per card (CR 121.2), so the card that makes the count `n` fires it; a life
/// gain counts its points (CR 119.9), so only `n == 1` — "the first time" —
/// has a meaning (the tally equals the gain's own amount), and a body that
/// already tests an intervening "if" keeps that one test (CR 603.4).
pub(super) fn nth_cond(on: On, n: u8, body: &Body, st: &Subtypes) -> Result<spell::Cond, Refusal> {
    if n == 0 {
        return Err("engine:nth each turn".into());
    }
    let id = match on {
        On::Draw => spell::tally::DRAWS,
        On::GainLife if n == 1 => spell::tally::LIFE_GAINED,
        // No M1 card gains life a second or later time in a turn: the tally
        // counts points, so "the second time" is not the tally's `2`.
        On::GainLife => return Err("engine:nth life gain".into()),
        _ => return Err("engine:nth each turn".into()),
    };
    if routine::trigger_cond_on(body, on, st)?.kind != spell::cond::NONE {
        return Err("engine:nth each turn with an intervening if".into());
    }
    Ok(spell::tally_nth(id, i16::from(n)))
}
