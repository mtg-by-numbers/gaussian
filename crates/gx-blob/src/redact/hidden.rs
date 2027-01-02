//! `gx-blob::redact::hidden`: renumbering and normalizing hidden library and
//! hand cards in a redacted blob so it reveals nothing about their original
//! slot numbers, incarnations, timestamps, facts or LKI links (CR 401.2,
//! 402.3; 12 "Redact"). Mirrors `gx_view::seat_view::redact_hidden` byte for
//! byte over raw blob sections.

use core::mem::offset_of;

use super::{Layout, PUBLIC_STATUS, hidden, payload, put, u16_at};
use crate::codec::{CodecError, Writer};
use crate::schema::Wire as _;
use gx_state::event::emit::{REPLACE_KIND, Row, frame as fr, withhold_rows};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, slot_at};
use gx_state::store::d04_control_stack::Control;
use gx_state::zone::{self, ZoneHeader, ZoneKind};

/// Maximum slots in any layout (`n8::S`); bounds fixed stack buffers.
const MAX_SLOTS: usize = gx_state::store::n8::S;

/// Whether the raw slot bytes `r` hold a live hidden card in a library or hand.
fn hidden_lib_or_hand(r: &[u8], seat: u8, n: usize) -> bool {
    let Some(&z) = r.get(slot_at::ZONE) else {
        return false;
    };
    hidden(r, seat, n) && matches!(zone::kind(z, n), ZoneKind::Library | ZoneKind::Hand)
}

/// Whether the raw slot bytes `r` hold a hidden card in zone `z`.
fn hidden_in(r: &[u8], z: u8, seat: u8, n: usize) -> bool {
    r.get(slot_at::ZONE) == Some(&z) && hidden(r, seat, n)
}

/// Packs the public observable fields kept on a hidden library/hand slot.
fn pack_meta(r: &[u8]) -> u32 {
    let st = u16_at(r, slot_at::STATUS) & PUBLIC_STATUS;
    let owner = r.get(slot_at::OWNER).copied().unwrap_or(0);
    u32::from(st) << 8 | u32::from(owner)
}

/// Segment `(start, len)` for zone header index `h` in raw `zones` bytes.
fn seg_bounds(zones: &[u8], h: usize, order_len: usize) -> (usize, usize) {
    let w = core::mem::size_of::<ZoneHeader>();
    let at = h * w;
    let Some(hdr) = zones.get(at..at + w) else {
        return (0, 0);
    };
    let start = usize::from(u16_at(hdr, offset_of!(ZoneHeader, start))).min(order_len);
    let len =
        usize::from(u16_at(hdr, offset_of!(ZoneHeader, len))).min(order_len.saturating_sub(start));
    (start, len)
}

/// Whether the reference `v` resolves to a hidden library or hand card.
fn names_hidden(v: u32, slots: &[u8], seat: u8, n: usize) -> bool {
    let r = ObjRef::from_u32(v);
    let at = usize::from(r.slot) * slot_at::SIZE;
    r.incarnation != 0
        && slots.get(at..at + slot_at::SIZE).is_some_and(|s| {
            u16_at(s, slot_at::INCARNATION) == r.incarnation && hidden_lib_or_hand(s, seat, n)
        })
}

/// Whether the reference `v` names the object that a card became in `to`, a library or hand, and is one no more.
fn left_a_pile(v: u32, to: u8, slots: &[u8], n: usize) -> bool {
    let r = ObjRef::from_u32(v);
    let at = usize::from(r.slot) * slot_at::SIZE;
    // Engine point (CR 402.3): wrong, the copy names the card as it was in the hand.
    r.incarnation != 0
        && matches!(zone::kind(to, n), ZoneKind::Library | ZoneKind::Hand)
        && !gx_state::mutant::on("seat-copy-names-what-was-in-a-hand")
        && slots
            .get(at..at + slot_at::SIZE)
            .is_some_and(|s| u16_at(s, slot_at::INCARNATION) != r.incarnation)
}

/// Whether the row that does `does` with the object `v` tells `seat` a hidden card. A move or a draw does by the slot when
/// that is a hidden library or hand card, before it or after it, or has left the game since (CR 400.2, 400.7, 800.4a), and
/// a draw that is done to all but who drew, wherever the card went.
fn tells_hidden(v: u32, does: Row, slots: &[u8], seat: u8, n: usize) -> bool {
    let r = ObjRef::from_u32(v);
    let at = usize::from(r.slot) * slot_at::SIZE;
    let gone = |s: &[u8]| s.get(slot_at::ZONE) == Some(&zone::NONE);
    let moved = |s: &[u8]| u16_at(s, slot_at::INCARNATION) != r.incarnation;
    r.incarnation != 0
        && does != Row::Names
        && (slots.get(at..at + slot_at::SIZE)).is_some_and(|s| {
            let drawn = matches!(does, Row::Draws(who) if who != seat);
            gone(s) || hidden_lib_or_hand(s, seat, n) || drawn && moved(s)
        })
}

/// Clears `Lki::new_ref` wherever it resolves to a hidden library or hand card, and wherever it names an object that a
/// library or hand had and that has moved on: how often the card moved there since is for nobody to tell (CR 402.3), and
/// nothing reads such a row to find it (CR 400.7).
fn blank_lki_hidden(lki: &mut [u8], slots: &[u8], seat: u8, n: usize) {
    let nr = offset_of!(Lki, new_ref);
    for row in lki.as_chunks_mut::<{ Lki::SIZE }>().0 {
        let v = u32::from(u16_at(row, nr + 2)) << 16 | u32::from(u16_at(row, nr));
        let to = <[u8]>::get(row, offset_of!(Lki, to)).copied().unwrap_or(0);
        if names_hidden(v, slots, seat, n) || left_a_pile(v, to, slots, n) {
            put(row, nr, &0u32.to_le_bytes());
        }
    }
}

/// Blanks the staged rows of every `Replace` frame that tell of a hidden library or hand card, as a
/// card about to be milled or just drawn ([`withhold_rows`]). Returns whether a frame lost its rows.
pub(super) fn blank_rows(
    frames: &mut [u8],
    ctl: &[u8],
    slots: &[u8],
    (seat, n): (u8, usize),
) -> bool {
    let used = usize::from(u16_at(ctl, offset_of!(Control, used))).min(frames.len());
    let depth = ctl.get(offset_of!(Control, depth)).copied().unwrap_or(0);
    let mut at = usize::from(u16_at(ctl, offset_of!(Control, top)));
    let mut told = false;
    for _ in 0..depth {
        let Some(h) = frames.get(at..at + fr::HEADER) else {
            break;
        };
        let (kind, below) = (h[fr::KIND], u16_at(h, fr::BELOW));
        let end = at + usize::from(u16_at(h, fr::SIZE));
        let Some(f) = frames.get_mut(at..end).filter(|_| end <= used) else {
            break;
        };
        told |= kind == REPLACE_KIND
            && withhold_rows(f, slots.len() / slot_at::SIZE, |v, does| {
                names_hidden(v, slots, seat, n) || tells_hidden(v, does, slots, seat, n)
            });
        if below == fr::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
    told
}

/// Writes the canonical hidden slot record into `slots[dst]` and zeroes `facts[dst]`.
fn write_hidden_slot(slots: &mut [u8], facts: &mut [u8], dst: usize, z: u8, meta: u32) {
    let at = dst * slot_at::SIZE;
    if let Some(s) = slots.get_mut(at..at + slot_at::SIZE) {
        let attach_head = u16_at(s, slot_at::ATTACH_HEAD);
        let mut clean = zone::FREE_SLOT;
        clean.incarnation = zone::HIDDEN_INCARNATION;
        clean.zone = z;
        clean.bits_owner = (meta & 0xff) as u8;
        clean.status = ((meta >> 8) & 0xffff) as u16;
        clean.attach_head = attach_head;
        let _ = clean.put(&mut Writer::new(s));
    }
    let fat = dst * 8;
    if let Some(f) = facts.get_mut(fat..fat + 8) {
        f.fill(0);
    }
}

/// Borrowed raw section slices touched by hidden-card renumbering.
struct BlobView<'a> {
    slots: &'a mut [u8],
    facts: &'a mut [u8],
    order: &'a mut [u8],
    zones: &'a [u8],
    seat: u8,
    n: usize,
}

/// Scratch arrays on the stack for one owner's hidden library + hand cards.
struct Buf {
    pool: [u16; MAX_SLOTS],
    pos: [u16; MAX_SLOTS],
    meta: [u32; MAX_SLOTS],
}

impl Buf {
    fn collect_zone(&mut self, start: usize, seg: &[u8], v: &BlobView<'_>, z: u8) -> usize {
        let mut count = start;
        for (p, chunk) in seg.as_chunks::<2>().0.iter().enumerate() {
            let si = u16::from_le_bytes(*chunk);
            let at = usize::from(si) * slot_at::SIZE;
            if let Some(s) = v.slots.get(at..at + slot_at::SIZE)
                && hidden_in(s, z, v.seat, v.n)
                && let (Some(dp), Some(dq), Some(dm)) = (
                    self.pool.get_mut(count),
                    self.pos.get_mut(count),
                    self.meta.get_mut(count),
                )
            {
                *dp = si;
                *dq = p as u16;
                *dm = pack_meta(s);
                count += 1;
            }
        }
        count
    }

    fn apply_range(
        &self,
        range: core::ops::Range<usize>,
        seg_start: usize,
        z: u8,
        v: &mut BlobView<'_>,
    ) {
        for k in range {
            let (Some(&dst), Some(&p), Some(&m)) = (
                self.pool.as_slice().get(k),
                self.pos.as_slice().get(k),
                self.meta.as_slice().get(k),
            ) else {
                continue;
            };
            put(
                v.order,
                (seg_start + usize::from(p)) * 2,
                &dst.to_le_bytes(),
            );
            write_hidden_slot(v.slots, v.facts, usize::from(dst), z, m);
        }
    }
}

/// Sorts a slice of little-endian `u16`s in `order` ascending by value.
fn sort_order_u16(seg: &mut [u8]) {
    let mut tmp = [0u16; MAX_SLOTS];
    let chunks = seg.as_chunks::<2>().0;
    let n = chunks.len().min(MAX_SLOTS);
    for (dst, src) in tmp.iter_mut().zip(chunks.iter()).take(n) {
        *dst = u16::from_le_bytes(*src);
    }
    if let Some(vals) = tmp.get_mut(..n) {
        vals.sort_unstable();
        for (dst, &val) in seg.as_chunks_mut::<2>().0.iter_mut().zip(vals.iter()) {
            *dst = val.to_le_bytes();
        }
    }
}

/// Renumbers hidden cards in `owner`'s library and hand using `buf`.
fn redact_owner(buf: &mut Buf, v: &mut BlobView<'_>, owner: usize) {
    let lib_z = zone::library(owner);
    let hand_z = zone::hand(owner);
    let order_len = v.order.len() / 2;
    let (lib_start, lib_len) = seg_bounds(v.zones, usize::from(lib_z), order_len);
    let (hand_start, hand_len) = seg_bounds(v.zones, usize::from(hand_z), order_len);
    let n_lib = match v.order.get(lib_start * 2..(lib_start + lib_len) * 2) {
        Some(seg) => buf.collect_zone(0, seg, v, lib_z),
        None => 0,
    };
    let total = match v.order.get(hand_start * 2..(hand_start + hand_len) * 2) {
        Some(seg) => buf.collect_zone(n_lib, seg, v, hand_z),
        None => n_lib,
    };
    if total == 0 {
        return;
    }
    if let Some(p) = buf.pool.get_mut(..total) {
        p.sort_unstable();
    }
    if let Some(m) = buf.meta.get_mut(n_lib..total) {
        m.sort_unstable();
    }
    buf.apply_range(0..n_lib, lib_start, lib_z, v);
    buf.apply_range(n_lib..total, hand_start, hand_z, v);
    if total > n_lib
        && let Some(seg) = v.order.get_mut(hand_start * 2..(hand_start + hand_len) * 2)
    {
        sort_order_u16(seg);
    }
}

/// Renumbers and normalizes hidden library and hand cards in the redacted blob
/// buffer `dst`, and clears `Lki::new_ref` where it points to such a card.
pub(super) fn renumber_hidden(
    layout: &Layout,
    blob: &[u8],
    dst: &mut [u8],
    seat: u8,
) -> Result<(), CodecError> {
    let (s0, s1) = payload(blob, layout.sections, "slots").ok_or(CodecError::Hash)?;
    let (fa0, fa1) = payload(blob, layout.sections, "facts").ok_or(CodecError::Hash)?;
    let (o0, o1) = payload(blob, layout.sections, "order").ok_or(CodecError::Hash)?;
    let (z0, z1) = payload(blob, layout.sections, "zones").ok_or(CodecError::Hash)?;
    let (k0, k1) = payload(blob, layout.sections, "lki").ok_or(CodecError::Hash)?;
    // Sections follow store order: slots < facts < order < zones < lki.
    let (head, lki_tail) = dst
        .split_at_mut_checked(k0)
        .ok_or(CodecError::Truncated { at: k0, need: k1 })?;
    let lki = lki_tail
        .get_mut(..k1 - k0)
        .ok_or(CodecError::Truncated { at: k0, need: k1 })?;
    let (head, zones_tail) = head
        .split_at_mut_checked(z0)
        .ok_or(CodecError::Truncated { at: z0, need: z1 })?;
    let zones = zones_tail
        .get(..z1 - z0)
        .ok_or(CodecError::Truncated { at: z0, need: z1 })?;
    let (head, order_tail) = head
        .split_at_mut_checked(o0)
        .ok_or(CodecError::Truncated { at: o0, need: o1 })?;
    let order = order_tail
        .get_mut(..o1 - o0)
        .ok_or(CodecError::Truncated { at: o0, need: o1 })?;
    let (head, facts_tail) = head
        .split_at_mut_checked(fa0)
        .ok_or(CodecError::Truncated { at: fa0, need: fa1 })?;
    let facts = facts_tail
        .get_mut(..fa1 - fa0)
        .ok_or(CodecError::Truncated { at: fa0, need: fa1 })?;
    let slots = head
        .get_mut(s0..s1)
        .ok_or(CodecError::Truncated { at: s0, need: s1 })?;
    let n = usize::from(layout.seats);
    blank_lki_hidden(lki, slots, seat, n);
    let mut buf = Buf {
        pool: [0; MAX_SLOTS],
        pos: [0; MAX_SLOTS],
        meta: [0; MAX_SLOTS],
    };
    let mut view = BlobView {
        slots,
        facts,
        order,
        zones,
        seat,
        n,
    };
    for owner in 0..n {
        redact_owner(&mut buf, &mut view, owner);
    }
    Ok(())
}
