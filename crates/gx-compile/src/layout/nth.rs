//! `gx-compile::layout::nth`: a triggered ability's "the Nth time this turn"
//! and "this ability triggers only once each turn" (`TriggerEvent::
//! NthEachTurn`, CR 603.2, 603.2h).
//!
//! A draw or a life gain counts the seat's tally of the event (CR 603.2,
//! 121.2, 119.9). "This ability triggers only once each turn"
//! (`TriggerEvent::OnceEachTurn`, CR 603.2h) on any event, a draw or a life
//! gain included, and any other event wrapped with a count of one, carry
//! [`this::ONCE_EACH_TURN`], which `gx-view::trig_index` turns into the
//! entry's once-each-turn flag and `gx-core::trigger` stamps when it fires:
//! never the tally, which would miss a turn in which the event happened
//! before the source arrived.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::effect::Body;
use gx_prog::spell::{self, On, this};

use crate::filter::{Refusal, Subtypes};
use crate::routine;

/// The trigger-time condition of "the Nth time this turn" (CR 603.2): the
/// seat's tally of the event, `gx_prog::spell::tally_nth`. A draw counts one
/// per card (CR 121.2), so the card that makes the count `n` fires it; a life
/// gain counts its points (CR 119.9), so only `n == 1` — "the first time" —
/// has a meaning (the tally equals the gain's own amount), and a body that
/// already tests an intervening "if" keeps that one test (CR 603.4).
fn tally(on: On, n: u8, body: &Body, st: &Subtypes) -> Result<spell::Cond, Refusal> {
    if n == 0 {
        return Err("engine:nth each turn".into());
    }
    let id = match on {
        On::Draw => spell::tally::DRAWS,
        On::Cast => spell::tally::CASTS,
        On::GainLife if n == 1 => spell::tally::LIFE_GAINED,
        // No M1 card gains life a second or later time in a turn: the tally
        // counts points, so "the second time" is not the tally's `2`.
        On::GainLife => return Err("engine:nth life gain".into()),
        _ => return Err("engine:nth each turn".into()),
    };
    // CR 102.1: "during each of your turns" rides on the tally row as a flag.
    let id = match routine::trigger_cond_on(body, on, st)? {
        c if c.kind == spell::cond::NONE => id,
        c if c.kind == spell::cond::ACTIVE && c.value == 1 => id | spell::tally::YOUR_TURN,
        _ => return Err("engine:nth each turn with an intervening if".into()),
    };
    Ok(spell::tally_nth(id, i16::from(n)))
}

/// A trigger row's condition and its extra `this` bits for the count `nth`
/// of its event (`None` for a plain trigger); `once` marks the "only once
/// each turn" limit (CR 603.2h), whose `nth` is `Some(1)`. A counters row
/// carries its own once-each-turn mark (`counters::ONCE`), so it adds no
/// condition here.
pub(super) fn cond(
    on: On,
    nth: Option<u8>,
    once: bool,
    counters: bool,
    body: &Body,
    st: &Subtypes,
) -> Result<(spell::Cond, u8), Refusal> {
    Ok(match nth {
        // CR 603.2h: the once-each-turn mark is on the row, not a tally.
        Some(_) if counters => (spell::Cond::NONE, 0),
        // CR 603.2h: once each turn is the row's own mark, never the tally.
        Some(1) if once => (
            routine::trigger_cond_on(body, on, st)?,
            this::ONCE_EACH_TURN,
        ),
        Some(n) if matches!(on, On::Draw | On::GainLife | On::Cast) => (tally(on, n, body, st)?, 0),
        // CR 603.2h, 603.4: once each turn, and any intervening "if" too.
        Some(1) => (
            routine::trigger_cond_on(body, on, st)?,
            this::ONCE_EACH_TURN,
        ),
        Some(_) => return Err("engine:nth each turn".into()),
        None => (routine::trigger_cond_on(body, on, st)?, 0),
    })
}
