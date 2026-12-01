//! Inherent triggered abilities of the designations (CR 726.2, 727.2):
//! sourceless, controlled by the seat that held the designation when they
//! triggered (an exception to CR 113.8).
//!
//! Only the monarch's end-step draw is built. The initiative's venture
//! (727.2) needs the dungeon machinery, which does not exist.

use super::*;
use gx_state::event::designation;

/// The `ability` word of the monarch's end-step draw: a stub index no card
/// definition uses (`ABILITY_RECORD` clear, so it is never read as a routine).
pub const MONARCH_DRAW: u16 = 0x7F01;

/// Whether `seat` holds designation `id` (CR 726.1, 727.1).
fn holds<G: EmitStore + ?Sized>(g: &mut G, seat: u8, id: u8) -> bool {
    g.regions()
        .seats
        .get(usize::from(seat))
        .is_some_and(|s| s.designations & (1 << id) != 0)
}

/// The beginning of `seat`'s end step (CR 513.1, 726.2): when the active seat
/// is the monarch, "that player draws a card" pends, sourceless, for it.
/// One `TriggerPend` in a batch of its own; nothing when it is not.
pub fn monarch_end_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
) -> Result<bool, TrigError> {
    if !holds(g, seat, designation::MONARCH) {
        return Ok(false);
    }
    let batch = next_batch(g)?;
    let p = Pending {
        source: 0,
        subject: 0,
        ability: MONARCH_DRAW,
        amount: 0,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: seat,
        flags: 0,
        reserve: 0,
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    Ok(true)
}
