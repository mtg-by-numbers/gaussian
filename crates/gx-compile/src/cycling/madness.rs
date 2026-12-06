//! `gx-compile::cycling::madness`: madness (CR 702.35a, 702.35b) as the
//! face's discard replacement and the cost its trigger casts for.
//!
//! CR 702.35a: "Madness [cost]" means "If a player would discard this card,
//! that player discards it, but exiles it instead of putting it into their
//! graveyard" and "When this card is exiled this way, its owner may cast it
//! by paying [cost] rather than paying its mana cost. If that player doesn't,
//! they put this card into their graveyard." CR 702.35b: casting it this way
//! is an alternative cost (CR 118.9).
//!
//! `Keyword::Madness(cost)` becomes two rows:
//!
//! | Row | Engine |
//! |---|---|
//! | one [`ReplDef`] on `Row.repl`: a `ZoneMove` to a graveyard from another zone (`ZoneClass::ToGraveyard`), cause discard only ([`DISCARDED`]), of the source itself in whatever zone it is (`filter::SELF_ANYWHERE`, CR 113.6), by the [`MADNESS`] routine | `gx-view::repl_index` lists it for the card in its hand; `gx-core::replace` sends the move to exile and marks the exiled card, whose mark pends the madness trigger (`gx-core::trigger::madness`) |
//! | `Row.madness`: the cost in pips | `Program::madness_cost`, the cost the trigger's cast pays (`gx-core::control::cast::origin::madness`) |
//!
//! Refused: `engine:madness cost` (a hybrid or Phyrexian pip, or `{X}`; the
//! front refuses `{X}` already), `engine:madness twice` (a second madness on
//! one face).

use crate::filter::Refusal;
use crate::layout::{Row, pips};
use crate::replace::{ReplDef, class, filter, kind, routine};
use gx_ir::cost::ManaCost;

/// The zone-move class bit of a move to a graveyard from a zone other than
/// the battlefield (`ZoneClass::ToGraveyard`): a discard is one (CR 701.9a).
pub const TO_GRAVEYARD: u16 = 1 << 7;

/// The qualifier row of a discard only (`gx_view::repl_index::qual::DISCARDED`).
pub const DISCARDED: u8 = 8;

/// The routine form that exiles a discarded card with madness instead and
/// marks it (`gx_view::repl_index::routine::MADNESS`, CR 702.35a).
pub const MADNESS: u8 = 13;

/// Compiles `Keyword::Madness(m)` into `row` (CR 702.35a, 702.35b).
pub(crate) fn keyword(m: &ManaCost, row: &mut Row) -> Result<(), Refusal> {
    if !m.flex.is_empty() || m.x > 0 {
        return Err("engine:madness cost".into());
    }
    if row.madness.is_some() {
        return Err("engine:madness twice".into());
    }
    row.madness = Some(pips(m));
    // The wrong compile (`MadnessNotReplaced`) leaves the discard alone.
    if !crate::toggle::on("madness-not-replaced") {
        row.repl.push(def());
    }
    Ok(())
}

/// The discard replacement of a card with madness (CR 702.35a, 614.1a).
pub const fn def() -> ReplDef {
    ReplDef {
        kind: kind::ZONE_MOVE,
        zq: TO_GRAVEYARD,
        qualifier: DISCARDED,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(MADNESS, 0),
        affected: filter::SELF_ANYWHERE,
        source: filter::ANY,
    }
}
