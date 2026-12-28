//! `gx-core::act::hand_known`: what the other seats still know of a hand that a card leaves without their seeing
//! which one (CR 400.2, 402.3).
//!
//! A seat that was shown cards of a hand knows them there ([`zone::known_in_hand`]). When a card goes from the
//! hand under a library, or face down onto the stack, the battlefield or into exile, that seat sees a card go and
//! not which one: from then on it knows neither that card nor any card left in the hand. The hand's only card is no
//! question: it stays known where it went ([`seen::SHOWN`] in a library, `PushSpell`'s fold on the stack, a
//! `LookAt` after the `TurnFaceDown` of any other).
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

/// A card that goes from a hand with nobody shown which.
pub(super) struct Leaves {
    /// Whose hand it was in.
    pub(super) seat: u8,
    /// Whether it was all there was in that hand.
    pub(super) alone: bool,
    /// The row that turns it face down where it goes, if it is a move to such a place.
    pub(super) down: Option<usize>,
    /// The other seats that know it.
    pub(super) knew: u8,
}

/// What is to be done once the row of a card that goes from a hand unseen is emitted.
pub(super) enum After {
    /// The other seats know no card left in the hand of this seat ([`forget`]).
    Forget(u8),
    /// The hand's only card: after this row, which turns it face down, these seats still know it
    /// ([`remember`]).
    Remember(usize, u8),
}

/// What row `i` of `rows` takes from a hand unseen, before it is emitted. `row` is a move or puts a card face down
/// onto the stack.
pub(super) fn leaves<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    i: usize,
    row: &Event,
) -> Option<Leaves> {
    let r = g.regions();
    let slot = ObjRef::from_u32(row.a).slot;
    let (from, known) = r.slots.get(usize::from(slot)).map(|s| (s.zone, s.known))?;
    if zone::kind(from, r.n) != ZoneKind::Hand {
        return None;
    }
    let mut down = None;
    let unseen = if cast_face_down(row) {
        true
    } else if row.cause == Cause::Create as u8 {
        false
    } else if zone::kind(zone::unpack_dest(row.c()).0, r.n) == ZoneKind::Library {
        row.b & seen::SHOWN == 0
    } else {
        // A `TurnFaceDown` in the same batch names the object it becomes.
        down = (rows.iter().enumerate().skip(i))
            .find(|(_, e)| e.kind == K::TurnFaceDown as u8 && ObjRef::from_u32(e.a).slot == slot)
            .map(|(j, _)| j);
        down.is_some()
    };
    // Engine point `only-card-of-a-hand-lost-in-library` (CR 402.3): wrong, it is lost as any other.
    let alone = zone::segment(r.order, r.zones, r.index, from).len() == 1
        && !gx_state::mutant::on("only-card-of-a-hand-lost-in-library");
    let seat = from / 3;
    (unseen && !zone::hand_stays_known()).then_some(Leaves {
        seat,
        alone,
        down,
        knew: known & !zone::widen_seat(seat, r.seat_facts),
    })
}

/// The hand's only card lies face down now, by `row`: `seats` knew it there and know what it is (CR 402.3).
#[cold]
#[inline(never)]
pub(super) fn remember<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    row: &Event,
    seats: u8,
    batch: u16,
) -> Result<(), ActError> {
    let look = Event::new(K::LookAt, batch)
        .with_a(row.a)
        .with_b(u32::from(seats));
    emit::<J, L, G>(g, d, log, &look, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
    Ok(())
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
