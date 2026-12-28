//! `gx-core::act::hand_known`: what the other seats still know of a hand that a card leaves without their seeing
//! which one (CR 400.2, 402.3).
//!
//! A seat that was shown cards of a hand knows them there ([`zone::known_in_hand`]). When a card goes from the
//! hand under a library, or face down onto the stack, the battlefield or into exile, that seat sees a card go and
//! not which one: from then on it knows neither that card nor any card left in the hand. The hand's only card is no
//! question: it stays known where it went ([`seen::SHOWN`] in a library, `PushSpell`'s fold on the stack).
//!
//! Cost: a row that can't be such a move pays the test of its kind in `quiet::emit_rows`; the walk over the hand
//! runs behind it.
//!
//! Design: [12-state-blob.md](../../../../docs/hld/12-state-blob.md), redaction.

use gx_state::event::emit::{cast_as, seen};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, ZoneKind};

use super::ActError;

/// Whether `row` puts a card face down onto the stack (CR 708.4).
#[inline(always)]
pub(super) fn cast_face_down(row: &Event) -> bool {
    row.kind == K::PushSpell as u8 && (row.c() >> 8) as u8 == cast_as::FACE_DOWN
}

/// The seat whose hand row `i` of `rows` takes a card from with nobody shown which, before it is emitted, and
/// whether the card is all there is in that hand. `row` is a move or puts a card face down onto the stack.
pub(super) fn leaves<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    i: usize,
    row: &Event,
) -> Option<(u8, bool)> {
    let r = g.regions();
    let slot = ObjRef::from_u32(row.a).slot;
    let from = r.slots.get(usize::from(slot))?.zone;
    if zone::kind(from, r.n) != ZoneKind::Hand {
        return None;
    }
    let unseen = if cast_face_down(row) {
        true
    } else if row.cause == Cause::Create as u8 {
        false
    } else if zone::kind(zone::unpack_dest(row.c()).0, r.n) == ZoneKind::Library {
        row.b & seen::SHOWN == 0
    } else {
        // A `TurnFaceDown` in the same batch names the object it becomes.
        rows.iter()
            .skip(i)
            .any(|e| e.kind == K::TurnFaceDown as u8 && ObjRef::from_u32(e.a).slot == slot)
    };
    // Engine point `only-card-of-a-hand-lost-in-library` (CR 402.3): wrong, it is lost as any other.
    let alone = zone::segment(r.order, r.zones, r.index, from).len() == 1
        && !gx_state::mutant::on("only-card-of-a-hand-lost-in-library");
    (unseen && !zone::hand_stays_known()).then_some((from / 3, alone))
}

/// Takes the cards left in the hand of `seat` out of what the other seats know.
#[cold]
#[inline(never)]
pub(super) fn forget<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    seat: u8,
    batch: u16,
) -> Result<(), ActError> {
    for at in 0.. {
        let r = g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        let Some(&slot) = hand.get(at) else { break };
        let Some(s) = r.slots.get(usize::from(slot)) else {
            continue;
        };
        let others = s.known & !zone::widen_seat(seat, r.seat_facts);
        if others == 0 {
            continue;
        }
        let me = ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        let row = Event::new(K::Conceal, batch)
            .with_a(me.to_u32())
            .with_b(u32::from(others));
        emit::<J, L, G>(g, d, log, &row, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
    }
    Ok(())
}
