//! `gx-view::seat_view`: what each seat may know.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md) ("Redact",
//! "Seat view agreement"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! One rule (CR 400.2, 708.2, 708.5): a seat knows a live object's identity
//! when the slot's `known` mask holds it. The `ZoneMove` fold keeps the mask
//! (every seat in a public zone, the owner in its hand, nobody in a
//! library), `TurnFaceDown` narrows it to the controller and `TurnFaceUp`
//! widens it to all, so no face-down test is needed here. An object a seat
//! does not know is shown as [`redact_slot`] leaves it: the unknown card,
//! with its zone, owner, controller, counters, damage and public status.
//!
//! [`sees`] and [`hidden`] are the per-slot query a session calls;
//! [`redact_slot`] is the store-side half of 12's agreement check, whose
//! blob-side half is `gx-blob::redact`. Both read only `KNOWN` and `ZONE`
//! and write nothing in the store. Cost: one byte test per slot asked; no
//! game state, no derived buffer, nothing per event: a game with no
//! session pays nothing.
//!
//! The derived view [`pull`] stays [`DeriveError::NotBuilt`]: the seat view
//! is computed on demand, not kept per transition.

use crate::derive::{self, Buffer, DeriveError, Program, Pull, Source, ViewId, Work};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone::{self, ZoneKind, status};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::SeatView;

/// The card id a seat sees for an object it does not know (12: the unknown
/// card key). Card id 0 is never a card definition.
pub const UNKNOWN_CARD: u16 = 0;

/// The `origin` of a redacted slot: none (15's subgame origin).
pub const NO_ORIGIN: u16 = 0xFFFF;

/// Status bits every seat sees of every object (12 "Redact": the public
/// status bits): tapped, face down, phased out, token, copy, summoning
/// sick, attacking, blocking. Flipped and transformed name a face, so a seat
/// that does not know the object does not see them.
pub const PUBLIC_STATUS: u16 = status::TAPPED
    | status::FACE_DOWN
    | status::PHASED_OUT
    | status::TOKEN
    | status::COPY
    | status::SICK
    | status::ATTACKING
    | status::BLOCKING;

/// Whether slot `s` holds an object (it is in a zone).
pub const fn live(s: &Slot, n: usize) -> bool {
    !matches!(zone::kind(s.zone, n), ZoneKind::None)
}

/// Whether `seat` knows the identity of the object in `s` (CR 400.2,
/// 708.5): a live slot whose `known` mask holds `seat`. A seat past the
/// mask's eight bits knows nothing.
pub const fn sees(s: &Slot, seat: u8, n: usize) -> bool {
    live(s, n) && seat < 8 && s.known & (1u8 << (seat & 7)) != 0
}

/// Whether the live object in `s` is hidden from `seat`.
pub const fn hidden(s: &Slot, seat: u8, n: usize) -> bool {
    live(s, n) && !sees(s, seat, n)
}

/// Whether `seat` knows slot `slot` of `slots`; `false` for a slot past the end.
pub fn sees_at(slots: &[Slot], slot: usize, seat: u8, n: usize) -> bool {
    slots.get(slot).is_some_and(|s| sees(s, seat, n))
}

/// `s` as a seat that does not know it sees it (12 "Redact"): the unknown
/// card, no face, no copiable values, no commander marker, no subgame
/// origin, public status bits only. Zone, owner, controller, position,
/// counters, damage and attachments stay.
pub fn redact_slot(s: &mut Slot) {
    s.card = UNKNOWN_CARD;
    s.face = 0;
    s.base = 0;
    s.cmdr = 0;
    s.origin = NO_ORIGIN;
    s.status &= PUBLIC_STATUS;
}

/// Redacts, in place, every slot of `slots` hidden from `seat` (a copy the
/// caller owns for export, never the game's store). Returns how many.
pub fn redact_slots(slots: &mut [Slot], seat: u8, n: usize) -> usize {
    let mut k = 0;
    for s in slots.iter_mut().filter(|s| hidden(s, seat, n)) {
        redact_slot(s);
        k += 1;
    }
    k
}

/// Blanks the value of every linked-ability record (CR 607) whose owning
/// object is hidden from `seat` (12 "Redact": a hidden object's named card
/// lives there, 702.106b), in a copy the caller owns. Returns how many.
pub fn redact_links(
    links: &mut [LinkedAbilityRecord],
    slots: &[Slot],
    seat: u8,
    n: usize,
) -> usize {
    let mut k = 0;
    for l in links.iter_mut() {
        let owner = usize::from(l.owner as u16);
        if l.owner != 0 && slots.get(owner).is_some_and(|s| hidden(s, seat, n)) {
            l.value = 0;
            k += 1;
        }
    }
    k
}

/// Pulls the view current; reports [`DeriveError::NotBuilt`]: the seat view
/// is a query, not a kept view.
pub fn pull<G, D, P, W>(g: &G, d: &mut D, p: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ID)
}
