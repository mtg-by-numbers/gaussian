//! `gx-view::seat_view::hidden`: renumbering and normalizing hidden library and
//! hand cards so a seat's copy reveals nothing about their original slot
//! numbers, incarnations, timestamps, facts or LKI links (CR 401.2, 402.3;
//! 12 "Redact").

use super::{PUBLIC_STATUS, hidden};
use gx_state::event::emit::{REDACTED_RESOLVE, REPLACE_KIND, Row, frame, withhold_rows};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::store::d04_control_stack::Control;
use gx_state::zone::{self, ZoneHeader, ZoneKind};

/// Maximum slots in any layout (`n8::S`); bounds fixed stack buffers.
const MAX_SLOTS: usize = gx_state::store::n8::S;

/// Whether `s` is a live hidden card in a library or hand.
fn hidden_lib_or_hand(s: &Slot, seat: u8, n: usize) -> bool {
    hidden(s, seat, n) && matches!(zone::kind(s.zone, n), ZoneKind::Library | ZoneKind::Hand)
}

/// Whether `s` is a hidden card in zone `z`.
fn hidden_in(s: &Slot, z: u8, seat: u8, n: usize) -> bool {
    s.zone == z && hidden(s, seat, n)
}

/// Packs the public observable fields kept on a hidden library/hand slot.
fn pack_meta(s: &Slot) -> u32 {
    u32::from(s.status & PUBLIC_STATUS) << 8 | u32::from(s.bits_owner)
}

/// Segment `(start, len)` for zone header index `h`, clamped to `order_len`.
fn seg_bounds(zones: &[ZoneHeader], h: usize, order_len: usize) -> (usize, usize) {
    let Some(zh) = zones.get(h) else {
        return (0, 0);
    };
    let start = usize::from(zh.start).min(order_len);
    let len = usize::from(zh.len).min(order_len.saturating_sub(start));
    (start, len)
}

/// Whether the reference `v` resolves to a hidden library or hand card.
fn names_hidden(v: u32, slots: &[Slot], seat: u8, n: usize) -> bool {
    let r = ObjRef::from_u32(v);
    r.incarnation != 0
        && slots
            .get(usize::from(r.slot))
            .is_some_and(|s| s.incarnation == r.incarnation && hidden_lib_or_hand(s, seat, n))
}

/// Whether the reference `v` names the object that a card became in `to`, a library or hand, and is one no more.
fn left_a_pile(v: u32, to: u8, slots: &[Slot], n: usize) -> bool {
    let r = ObjRef::from_u32(v);
    r.incarnation != 0
        && matches!(zone::kind(to, n), ZoneKind::Library | ZoneKind::Hand)
        && slots
            .get(usize::from(r.slot))
            .is_some_and(|s| s.incarnation != r.incarnation)
}

/// Whether the row that does `does` with the object `v` tells `seat` a hidden card. A move or a draw does by the slot when
/// that is a hidden library or hand card, before it or after it, or has left the game since (CR 400.2, 400.7, 800.4a), and
/// a draw that is done to all but who drew, wherever the card went.
fn tells_hidden(v: u32, does: Row, slots: &[Slot], seat: u8, n: usize) -> bool {
    let r = ObjRef::from_u32(v);
    r.incarnation != 0
        && does != Row::Names
        && (slots.get(usize::from(r.slot))).is_some_and(|s| {
            let drawn = matches!(does, Row::Draws(who) if who != seat);
            s.zone == zone::NONE
                || hidden_lib_or_hand(s, seat, n)
                || drawn && s.incarnation != r.incarnation
        })
}

/// Clears `Lki::new_ref` wherever it resolves to a hidden library or hand card, and wherever it names an object that a
/// library or hand had and that has moved on: how often the card moved there since is for nobody to tell (CR 402.3), and
/// nothing reads such a row to find it (CR 400.7).
fn blank_lki_hidden(lki: &mut [Lki], slots: &[Slot], seat: u8, n: usize) {
    for row in lki.iter_mut() {
        if names_hidden(row.new_ref, slots, seat, n) || left_a_pile(row.new_ref, row.to, slots, n) {
            row.new_ref = 0;
        }
    }
}

/// Blanks the staged rows of every `Replace` frame that tell of a hidden library or hand card, as a
/// card about to be milled or just drawn ([`withhold_rows`]), and marks the copy as one that is not played on from.
/// Call it after [`super::redact_slots`] and before [`redact_hidden`], which numbers those cards anew.
pub fn redact_rows(frames: &mut [u8], control: &mut Control, slots: &[Slot], seat: u8, n: usize) {
    let used = usize::from(control.used).min(frames.len());
    let mut at = usize::from(control.top);
    for _ in 0..control.depth {
        let Some(&[kind, _, s0, s1, _, _, b0, b1]) = frames.get(at..at + frame::HEADER) else {
            break;
        };
        let end = at + usize::from(u16::from_le_bytes([s0, s1]));
        let Some(f) = frames.get_mut(at..end).filter(|_| end <= used) else {
            break;
        };
        if kind == REPLACE_KIND
            && withhold_rows(f, slots.len(), |v, does| {
                names_hidden(v, slots, seat, n) || tells_hidden(v, does, slots, seat, n)
            })
        {
            control.flags |= REDACTED_RESOLVE;
        }
        let below = u16::from_le_bytes([b0, b1]);
        if below == frame::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
}

/// Writes the canonical hidden slot record into `slots[dst]` and zeroes `facts[dst]`.
fn write_hidden_slot(slots: &mut [Slot], facts: &mut [u64], dst: usize, z: u8, meta: u32) {
    if let Some(s) = slots.get_mut(dst) {
        let attach_head = s.attach_head;
        let mut clean = zone::FREE_SLOT;
        clean.incarnation = zone::HIDDEN_INCARNATION;
        clean.zone = z;
        clean.bits_owner = (meta & 0xff) as u8;
        clean.status = ((meta >> 8) & 0xffff) as u16;
        clean.attach_head = attach_head;
        *s = clean;
    }
    if let Some(f) = facts.get_mut(dst) {
        *f = 0;
    }
}

/// Borrowed store slices touched by hidden-card renumbering.
struct View<'a> {
    slots: &'a mut [Slot],
    facts: &'a mut [u64],
    order: &'a mut [u16],
    zones: &'a [ZoneHeader],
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
    fn collect_zone(&mut self, start: usize, seg: &[u16], v: &View<'_>, z: u8) -> usize {
        let mut count = start;
        for (p, &si) in seg.iter().enumerate() {
            if let Some(s) = v.slots.get(usize::from(si))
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
        v: &mut View<'_>,
    ) {
        for k in range {
            let (Some(&dst), Some(&p), Some(&m)) =
                (self.pool.get(k), self.pos.get(k), self.meta.get(k))
            else {
                continue;
            };
            if let Some(o) = v.order.get_mut(seg_start + usize::from(p)) {
                *o = dst;
            }
            write_hidden_slot(v.slots, v.facts, usize::from(dst), z, m);
        }
    }
}

/// Renumbers hidden cards in `owner`'s library and hand using `buf`.
fn redact_owner(buf: &mut Buf, v: &mut View<'_>, owner: usize) {
    let lib_z = zone::library(owner);
    let hand_z = zone::hand(owner);
    let (lib_start, lib_len) = seg_bounds(v.zones, usize::from(lib_z), v.order.len());
    let (hand_start, hand_len) = seg_bounds(v.zones, usize::from(hand_z), v.order.len());
    let n_lib = match v.order.get(lib_start..lib_start + lib_len) {
        Some(seg) => buf.collect_zone(0, seg, v, lib_z),
        None => 0,
    };
    let total = match v.order.get(hand_start..hand_start + hand_len) {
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
        && let Some(seg) = v.order.get_mut(hand_start..hand_start + hand_len)
    {
        seg.sort_unstable();
    }
}

/// Renumbers and normalizes hidden library and hand cards so a seat's copy
/// reveals nothing about their original slot numbers, incarnations,
/// timestamps, facts, or who else knows them (CR 401.2, 402.3; 12 "Redact"),
/// and clears `Lki::new_ref` where it points to such a card. Call after
/// [`super::redact_slots`], [`super::redact_links`], [`super::redact_left`],
/// [`super::redact_frames`], [`super::redact_counts`], [`super::redact_drawn`] and [`redact_rows`].
pub fn redact_hidden(
    slots: &mut [Slot],
    facts: &mut [u64],
    order: &mut [u16],
    zones: &[ZoneHeader],
    lki: &mut [Lki],
    seat: u8,
    n: usize,
) {
    blank_lki_hidden(lki, slots, seat, n);
    let mut buf = Buf {
        pool: [0; MAX_SLOTS],
        pos: [0; MAX_SLOTS],
        meta: [0; MAX_SLOTS],
    };
    let mut view = View {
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
}
