//! `gx-core::act::entering::spell_entry`: an instant or sorcery card never
//! enters the battlefield face up (CR 400.4a, 304.4, 307.4).
//!
//! Design: [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md);
//! module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::event::Event;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::derive::Program;

use super::{enter_face_of, meld, turned_face_down};

/// Whether non-`Create`, non-`Cease` `ZoneMove` `ev` of slot `s` onto the
/// battlefield would put an instant or sorcery card onto the battlefield face
/// up (CR 400.4a, 304.4, 307.4): dropped unless paired with a `TurnFaceDown`
/// (manifest or cloak, CR 701.40a, 701.58a) or already face down on the stack
/// (CR 708.2).
#[inline]
pub(super) fn is_spell_entry(
    prog: &dyn Program,
    events: &[Event],
    ev: &Event,
    s: &Slot,
    n: usize,
) -> bool {
    let (card, face) = meld::face(events, ev).unwrap_or((s.card, enter_face_of(ev, s)));
    // Engine point (CR 400.4): wrong, only a sorcery card is barred; an
    // instant card enters.
    let barred = if gx_state::mutant::on("instant-card-enters") {
        1 << 13
    } else {
        crate::exec::faces::SPELL_TYPES
    };
    prog.face(card, face).types & barred != 0
        && !(s.status & zone::status::FACE_DOWN != 0 && s.zone == zone::stack(n))
        && !turned_face_down(events, ev)
        // Engine point (CR 400.4a): the stop reads the origin, so a card that
        // is not in a hand enters.
        && !(gx_state::mutant::on("spell-entry-hand-only")
            && zone::kind(s.zone, n) != zone::ZoneKind::Hand)
}
