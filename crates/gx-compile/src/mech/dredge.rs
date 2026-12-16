//! `gx-compile::mech::dredge`: dredge (CR 702.52a, 702.52b) as the face's
//! optional draw replacement that works from a graveyard.
//!
//! `Keyword::Dredge(n)` becomes one [`ReplDef`] on `Row.repl`: a `Draw` event,
//! optional (the drawing seat may decline, CR 616.1), affected
//! [`filter::GRAVEYARD_OWNER`] (the card's owner draws, the card is in a
//! graveyard, and the library holds at least `n` cards, CR 702.52b), routine
//! [`routine::ZONE_REPL`] with `DREDGE | n` (`gx_view::repl_index::everywhere`):
//! mill `n` cards and return the card to its owner's hand instead of drawing.
//! The index lists it only while the card is in a graveyard, so a permanent with
//! dredge offers nothing on the battlefield (CR 702.52a).
//!
//! Refused: `engine:dredge twice` (a second dredge on one face).

use crate::filter::Refusal;
use crate::layout::Row;
use crate::replace::{ReplDef, class, filter, flags, kind, routine};

/// Compiles `Keyword::Dredge(n)` into `row` (CR 702.52a).
pub(crate) fn keyword(n: u8, row: &mut Row) -> Result<(), Refusal> {
    if row
        .repl
        .iter()
        .any(|d| d.affected == filter::GRAVEYARD_OWNER)
    {
        return Err("engine:dredge twice".into());
    }
    // The wrong compiles: `DredgeNotCompiled` writes no replacement and
    // `DredgeCountOneOver` asks for one card more than printed.
    if !crate::toggle::on("dredge-not-compiled") {
        let n = n.saturating_add(u8::from(crate::toggle::on("dredge-count-one-over")));
        row.repl.push(def(n));
    }
    Ok(())
}

/// The draw replacement of a card with dredge `n` (CR 702.52a, 614.1a).
pub const fn def(n: u8) -> ReplDef {
    ReplDef {
        kind: kind::DRAW,
        zq: 0,
        qualifier: 0,
        class: class::OTHER,
        flags: flags::OPTIONAL,
        routine: routine::code(routine::ZONE_REPL, routine::DREDGE | n as u16),
        affected: filter::GRAVEYARD_OWNER,
        source: filter::ANY,
    }
}
