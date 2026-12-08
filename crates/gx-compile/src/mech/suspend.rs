//! `gx-compile::mech::suspend`: suspend (CR 702.62a) as the face's
//! [`Mech::suspend`](super::Mech::suspend), the number of time counters and
//! the cost of its special action (CR 116.2f).
//!
//! The three abilities are the engine's, read through `Program::suspend`:
//! the special action that exiles the card from its owner's hand
//! (`gx-core::control::special::suspend`), and the upkeep and last-counter
//! triggers that function in exile (`gx-core::trigger::suspend`).
//!
//! A hybrid or Phyrexian pip rides in `Row::suspend_legs` (CR 107.4e, 602.2b);
//! more than eight refuse `engine:flex pip in ability cost`.
//!
//! Refused: `engine:suspend cost` (`{X}`), `engine:suspend count` (more than
//! [`MAX`] time counters), `engine:suspend twice` (a second suspend on one
//! face).

use crate::filter::Refusal;
use crate::layout::{Row, pips};
use gx_ir::cost::ManaCost;

/// The most time counters a special action puts on a card (the engine's
/// routine table, `gx-core::control::special::suspend::MAX`).
pub const MAX: u8 = 15;

/// Compiles `Keyword::Suspend(n, m)` into `row` (CR 702.62a).
pub(super) fn keyword(n: u8, m: &ManaCost, row: &mut Row) -> Result<(), Refusal> {
    if m.x > 0 {
        return Err("engine:suspend cost".into());
    }
    if n == 0 || n > MAX {
        return Err("engine:suspend count".into());
    }
    if row.mech.suspend.is_some() {
        return Err("engine:suspend twice".into());
    }
    // The wrong compile (`SuspendOneCounter`) exiles the card with one.
    let n = if crate::toggle::on("suspend-one-counter") {
        1
    } else {
        n
    };
    // CR 107.4e, 107.4f, 602.2b: each symbol is announced as an ability's.
    row.suspend_legs = super::flex_legs(m)?;
    row.mech.suspend = Some((n, pips(m)));
    Ok(())
}
