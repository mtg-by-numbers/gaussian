//! A spell on the stack lists one kind of row: "when this spell is countered"
//! (CR 701.6a, 603.10e). A permanent's triggered abilities function on the
//! battlefield; a spell's do not, except this one, whose source is the spell as
//! it last existed on the stack. The row looks back (`On::Countered` is a
//! look-back event), so the counter's `ZoneMove` finds it in the pre-batch
//! index although the spell has left the stack by then.

use crate::derive::Program;
use gx_prog::spell::{MAX_TRIGGERS, On, Trigger, this};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

/// Whether `t` is a row about its own source being countered.
fn own_countered(t: &Trigger<'_>) -> bool {
    t.on == On::Countered && t.this & this::RELATION_MASK == this::SOURCE
}

/// The face of a spell on the stack that can carry such a row: not a copy
/// (CR 707.10: a copy is never cast), not face down (CR 708.2a), not an
/// ability, not stripped of its abilities in layer 6 (CR 613.1f).
pub(super) fn face(
    prog: &dyn Program,
    (chars, copies): (&[u8], bool),
    slot: &Slot,
    si: usize,
) -> Option<(u16, u8)> {
    // Engine point: a spell on the stack lists no row of its own.
    if gx_state::mutant::on("countered-stack-row-unlisted") {
        return None;
    }
    (prog.has_triggers()
        && slot.stack_source == 0
        && slot.status & (status::COPY | status::PHASED_OUT) == 0
        && crate::chars::flags_at(chars, si) & crate::chars::ch_flag::LOST_ALL == 0)
        .then(|| crate::chars::ability_face(prog, copies, slot, chars, si))
        .flatten()
}

/// The own-countered rows of face `(card, face)`.
pub(super) fn rows<'p>(
    prog: &'p dyn Program,
    (card, face): (u16, u8),
) -> impl Iterator<Item = Trigger<'p>> {
    (0..MAX_TRIGGERS)
        .map_while(move |k| prog.trigger(card, face, k))
        .filter(own_countered)
}
