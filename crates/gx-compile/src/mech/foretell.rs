//! `gx-compile::mech::foretell`: foretell (CR 702.143a) as the face's
//! [`Mech::foretell`](super::Mech::foretell), the cost its owner may cast it
//! for once foretold.
//!
//! Both halves are the engine's, read through `Program::foretell_cost`: the
//! special action that pays {2} and exiles the card from its owner's hand
//! face down (CR 116.2h, 702.143b; `gx-core::control::special::foretell`),
//! and the cast from exile on a later turn for this cost
//! (`gx-core::control::cast::origin::foretell`).
//!
//! Refused: `engine:flex pip in ability cost` (a hybrid or Phyrexian pip),
//! `engine:foretell cost` (`{X}`), `engine:foretell twice` (a second
//! foretell on one face).

use crate::filter::Refusal;
use crate::layout::{Row, pips};
use gx_ir::cost::ManaCost;

/// Compiles `Keyword::Foretell(m)` into `row` (CR 702.143a).
pub(super) fn keyword(m: &ManaCost, row: &mut Row) -> Result<(), Refusal> {
    if !m.flex.is_empty() {
        return Err("engine:flex pip in ability cost".into());
    }
    if m.x > 0 {
        return Err("engine:foretell cost".into());
    }
    if row.mech.foretell.is_some() {
        return Err("engine:foretell twice".into());
    }
    row.mech.foretell = Some(pips(m));
    Ok(())
}
