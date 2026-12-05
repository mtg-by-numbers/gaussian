//! `gx-compile::mech::suspend`: suspend (CR 702.62a) as the face's
//! [`Mech::suspend`](super::Mech::suspend), the number of time counters and
//! the cost of its special action (CR 116.2f).
//!
//! The three abilities are the engine's, read through `Program::suspend`:
//! the special action that exiles the card from its owner's hand
//! (`gx-core::control::special::suspend`), and the upkeep and last-counter
//! triggers that function in exile (`gx-core::trigger::suspend`).
//!
//! Refused: `engine:flex pip in ability cost` (a hybrid or Phyrexian pip),
//! `engine:suspend cost` (`{X}`), `engine:suspend count` (more than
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
    if !m.flex.is_empty() {
        return Err("engine:flex pip in ability cost".into());
    }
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
    row.mech.suspend = Some((n, pips(m)));
    Ok(())
}
