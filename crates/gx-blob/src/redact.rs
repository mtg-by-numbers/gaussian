//! `gx-blob::redact`: a blob to a seat blob.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md) ("Redact",
//! "Seat view agreement"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`redact`] checks the whole blob (as `decode` does), copies it into the
//! caller's buffer, and there, for every live object whose `known` mask
//! lacks the seat (CR 400.2; face-down objects too, 708.5: the fold keeps
//! their mask at the controller), writes the unknown card, no face, no
//! copiable values, no commander marker, no subgame origin and the public
//! status bits only; then blanks the value of every linked-ability record
//! (CR 607) whose owner is so hidden (702.106b), and seals the header's hash
//! again. Zone, owner, controller, position and counters stay. It reads the
//! blob's bytes only, never `gx-view`: `gx-view::seat_view` is the other
//! half of 12's agreement check, and tests hold the two equal.
//!
//! Not yet: a library becomes its count plus known positions, and the
//! re-canonicalisation, both wait on `canon` (the slot order is the
//! identity today, so a slot's index is still in the seat blob).
//!
//! Cost: one pass over the slot and link sections; no allocation.

use core::mem::offset_of;

use crate::codec::{CodecError, Reader, check_blob, seal};
use crate::schema::d12_state_blob::BlobHeader;
use crate::schema::{Section, Wire, frame};
use gx_state::store::d01_store_identity_zones::slot_at;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone::{self, ZoneKind, status};

/// The card id written for an unknown object (12: the unknown card key).
pub const UNKNOWN_CARD: u16 = 0;
/// The `origin` written for an unknown object: none.
pub const NO_ORIGIN: u16 = 0xFFFF;
/// Status bits kept on an unknown object (12: the public status bits).
pub const PUBLIC_STATUS: u16 = status::TAPPED
    | status::FACE_DOWN
    | status::PHASED_OUT
    | status::TOKEN
    | status::COPY
    | status::SICK
    | status::ATTACKING
    | status::BLOCKING;

/// One store layout's blob: its sections, schema and seats.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// Its sections in store order.
    pub sections: &'static [Section],
    /// Its schema version.
    pub schema: u16,
    /// Its seats.
    pub seats: u8,
}

/// The four-seat store's blob.
pub const N4: Layout = Layout {
    sections: &crate::schema::n4::SECTIONS,
    schema: crate::schema::n4::SCHEMA,
    seats: crate::schema::n4::SEATS,
};

/// The eight-seat store's blob.
pub const N8: Layout = Layout {
    sections: &crate::schema::n8::SECTIONS,
    schema: crate::schema::n8::SCHEMA,
    seats: crate::schema::n8::SEATS,
};

/// The payload range of section `name`.
fn payload(sections: &[Section], name: &str) -> Option<(usize, usize)> {
    let mut at = BlobHeader::BYTES;
    for s in sections {
        let start = at + frame::SIZE;
        if s.name == name {
            return Some((start, start + s.bytes));
        }
        at = start + s.bytes;
    }
    None
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    let mut x = [0u8; 2];
    if let Some(src) = b.get(at..at + 2) {
        x.copy_from_slice(src);
    }
    u16::from_le_bytes(x)
}

fn put(b: &mut [u8], at: usize, x: &[u8]) {
    if let Some(dst) = b.get_mut(at..at + x.len()) {
        dst.copy_from_slice(x);
    }
}

/// Whether the slot record `r` is live and hidden from `seat`.
fn hidden(r: &[u8], seat: u8, n: usize) -> bool {
    let (Some(&z), Some(&known)) = (r.get(slot_at::ZONE), r.get(slot_at::KNOWN)) else {
        return false;
    };
    let live = !matches!(zone::kind(z, n), ZoneKind::None);
    live && (seat >= 8 || known & (1u8 << (seat & 7)) == 0)
}

/// One slot record as a seat that does not know it sees it.
fn blank(r: &mut [u8]) {
    put(r, slot_at::CARD, &UNKNOWN_CARD.to_le_bytes());
    put(r, slot_at::FACE, &[0]);
    put(r, slot_at::BASE, &0u32.to_le_bytes());
    put(r, slot_at::CMDR, &[0]);
    put(r, slot_at::ORIGIN, &NO_ORIGIN.to_le_bytes());
    let st = u16_at(r, slot_at::STATUS) & PUBLIC_STATUS;
    put(r, slot_at::STATUS, &st.to_le_bytes());
}

/// Writes blob `blob` redacted to seat `seat` into `out`; returns its length.
/// A bad blob writes nothing the caller may read (the checks of `decode`).
pub fn redact(layout: &Layout, blob: &[u8], seat: u8, out: &mut [u8]) -> Result<usize, CodecError> {
    let c = check_blob(blob, layout.sections, layout.schema, layout.seats)?;
    let end = blob.len();
    let have = out.len();
    let dst = out
        .get_mut(..end)
        .ok_or(CodecError::Space { need: end, have })?;
    let src = blob
        .get(..end)
        .ok_or(CodecError::Truncated { at: 0, need: end })?;
    dst.copy_from_slice(src);
    let n = usize::from(layout.seats);
    let (s0, s1) = payload(layout.sections, "slots").ok_or(CodecError::Hash)?;
    let slots = dst
        .get_mut(s0..s1)
        .ok_or(CodecError::Truncated { at: s0, need: s1 })?;
    for r in slots.as_chunks_mut::<{ slot_at::SIZE }>().0 {
        if hidden(r, seat, n) {
            blank(r);
        }
    }
    let (l0, l1) = payload(layout.sections, "links").ok_or(CodecError::Hash)?;
    let (head, links) = dst
        .split_at_mut_checked(l0)
        .ok_or(CodecError::Truncated { at: l0, need: l1 })?;
    let slots = head
        .get(s0..s1)
        .ok_or(CodecError::Truncated { at: s0, need: s1 })?;
    let links = links
        .get_mut(..l1 - l0)
        .ok_or(CodecError::Truncated { at: l0, need: l1 })?;
    for r in links.as_chunks_mut::<{ LinkedAbilityRecord::SIZE }>().0 {
        let owner = u16_at(r, offset_of!(LinkedAbilityRecord, owner));
        let inc = u16_at(r, offset_of!(LinkedAbilityRecord, owner) + 2);
        let at = usize::from(owner) * slot_at::SIZE;
        let hid = slots
            .get(at..at + slot_at::SIZE)
            .is_some_and(|s| hidden(s, seat, n));
        if (owner, inc) != (0, 0) && hid {
            put(
                r,
                offset_of!(LinkedAbilityRecord, value),
                &0u16.to_le_bytes(),
            );
        }
    }
    if let Some(at) = c.mark {
        blank_marks(dst.get_mut(at..).unwrap_or(&mut []));
    }
    let mut h = BlobHeader::ZERO;
    h.get(&mut Reader::new(out))?;
    seal(out, end, h)?;
    Ok(end)
}

/// Zeroes the saved bytes of every undo record in a mark section (cursor,
/// records, marks): prior bytes can hold a hidden card's identity (a draw
/// under the mark), and a seat view is never rolled back. Record headers
/// stay, so the section still decodes (12 "Redact").
fn blank_marks(sec: &mut [u8]) {
    use gx_state::journal::{CURSOR_BYTES, KEEP_BYTES, region};
    let Some((cur, rec)) = sec.split_at_mut_checked(CURSOR_BYTES) else {
        return;
    };
    let head = cur
        .first_chunk::<4>()
        .map_or(0, |b| u32::from_le_bytes(*b) as usize);
    let mut at = 0usize;
    while at < head {
        let (reg, len) = match rec.get(at..at + 2) {
            Some(&[r, l]) => (r, usize::from(l)),
            _ => return,
        };
        let body = if reg == region::KEEP {
            KEEP_BYTES * len
        } else {
            len.next_multiple_of(8)
        };
        let from = at + gx_state::journal::UndoRec::SIZE;
        if let Some(b) = rec.get_mut(from..from + body) {
            b.fill(0);
        }
        at = from + body;
    }
}
