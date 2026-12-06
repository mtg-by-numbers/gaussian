//! `gx-core::control::sba::bestow`: the exception to 704.5m for a bestowed
//! Aura (CR 702.103f, 702.103g).
//!
//! A bestowed Aura (face 1 of a card with bestow, `layout::BESTOW`) that is
//! unattached, attached to an illegal object, or phased in unattached does
//! not go to the graveyard: it becomes unattached (when it is attached) and
//! ceases to be bestowed (`SetFace` `BESTOW_END`), so it is the creature
//! card's face again, on the battlefield. Cost: one layout read per 704.5m
//! candidate.
//!
//! Design: [09-sba.md](../../../../../docs/hld/09-sba.md), [702-b-faces.md](../../../../../docs/rules/702-b-faces.md).

use gx_state::event::emit::face_change;
use gx_state::event::{Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_view::ce::part::layout;

use super::StepError;
use super::rows::Rows;

/// Stages the rows of 704.5m candidate `s` (object `o`) when it is a
/// bestowed Aura, and says so; false leaves it to the graveyard move.
pub(super) fn stays(
    prog: &dyn gx_view::derive::Program,
    s: &Slot,
    o: u32,
    rows: &mut Rows<'_>,
) -> Result<bool, StepError> {
    // The wrong engine (scoped point `BestowedAuraToGraveyard`) puts it into
    // its owner's graveyard as any Aura (704.5m).
    if s.face != 1
        || prog.layout(s.card) != layout::BESTOW
        || gx_state::mutant::on("bestowed-aura-to-graveyard")
    {
        return Ok(false);
    }
    if s.attached != ObjRef::NONE.to_u32() {
        rows.push(Event::new(K::Unattach, 0).with_a(o))?;
    }
    rows.push(
        Event::new(K::SetFace, 0)
            .with_a(o)
            .with_cause(face_change::BESTOW_END),
    )?;
    Ok(true)
}
