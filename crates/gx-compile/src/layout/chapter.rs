//! `gx-compile::layout::chapter`: Saga chapter abilities (CR 715.2) and the
//! intrinsic lore entry (CR 715.3a).
//!
//! A chapter ability compiles as an ordinary trigger row on `On::Chapter`
//! about its own Saga (CR 715.2b "this Saga"; [`super::trigger_row`]).
//! [`note`] records each row's chapter number beside it in `Row::chapters`
//! and [`finish`] pads that list to the trigger list, sets the final chapter
//! (CR 715.2d, the greatest number) and gives the Saga its entry with one
//! lore counter (CR 715.3a, 122.1). A Saga with read ahead (`Row::read_ahead`,
//! set by its keyword) gets no intrinsic lore entry: it enters with the chosen
//! number of lore counters instead (CR 702.155b, 715.3b), which the engine's
//! entry stage asks for (`Program::read_ahead`).

use gx_ir::ability::TriggerEvent;
use gx_ir::card::Card;

use super::Row;
use crate::filter::Refusal;
use crate::routine::counter::LORE;

/// The subtype whose faces enter with a lore counter (CR 715.1).
const SAGA: &str = "Saga";

/// Records that the trigger just pushed onto `row.triggers` came from `event`:
/// its chapter number, or nothing for any other event.
pub(super) fn note(event: &TriggerEvent, row: &mut Row) {
    let TriggerEvent::Chapter(n) = event else {
        return;
    };
    let at = row.triggers.len().saturating_sub(1);
    row.chapters.resize(at, 0);
    row.chapters.push(*n);
}

/// Completes a compiled face: `chapters` aligned with `triggers`, the final
/// chapter, and the Saga's intrinsic lore entry. A face with no chapter
/// ability changes nothing.
pub(super) fn finish(c: &Card, row: &mut Row) -> Result<(), Refusal> {
    row.final_chapter = row.chapters.iter().copied().max().unwrap_or(0);
    if row.final_chapter == 0 {
        row.chapters.clear();
        return Ok(());
    }
    row.chapters.resize(row.triggers.len(), 0);
    if c.subtypes.iter().any(|s| s == SAGA) && !row.read_ahead {
        // CR 715.3a: "As a Saga enters, its controller puts a lore counter on it."
        // (A Saga with read ahead chooses its count instead, CR 702.155b.)
        let free = row
            .enter
            .counters
            .iter_mut()
            .find(|p| p.0 == 0)
            .ok_or("compile:entry counters")?;
        *free = (LORE, 1, false);
    }
    Ok(())
}
