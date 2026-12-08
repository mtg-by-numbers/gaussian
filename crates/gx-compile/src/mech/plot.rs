//! `gx-compile::mech::plot`: plot (CR 702.170a) as the face's
//! [`Mech::plot`](super::Mech::plot), the cost of its special action.
//!
//! Both halves are the engine's, read through `Program::plot_cost`: the
//! special action that pays this cost and exiles the card from its owner's
//! hand face up during their main phase with the stack empty (CR 116.2k,
//! 702.170a, 702.170b; `gx-core::control::special::plot`), and the cast of
//! the plotted card from exile on a later turn without paying its mana cost
//! (CR 702.170d; `gx-core::control::cast::origin::plot`).
//!
//! A hybrid or Phyrexian pip rides in `Row::plot_legs` (CR 107.4e, 602.2b);
//! more than eight refuse `engine:flex pip in ability cost`.
//!
//! Refused: `engine:plot cost` (`{X}`), `engine:plot twice` (a second plot on one
//! face).

use crate::filter::Refusal;
use crate::layout::{Row, pips};
use gx_ir::cost::ManaCost;

/// Compiles `Keyword::Plot(m)` into `row` (CR 702.170a).
pub(super) fn keyword(m: &ManaCost, row: &mut Row) -> Result<(), Refusal> {
    if m.x > 0 {
        return Err("engine:plot cost".into());
    }
    if row.mech.plot.is_some() {
        return Err("engine:plot twice".into());
    }
    // CR 107.4e, 107.4f, 602.2b: each symbol is announced as an ability's.
    row.plot_legs = super::flex_legs(m)?;
    row.mech.plot = Some(pips(m));
    Ok(())
}
