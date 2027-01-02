//! External store patches held by a suspended `Replace` frame (CR 707.2, 800.4a).
//!
//! A `Replace` frame's staged rows (plain `flags == 0` or packed `flags == 1`) may name a store
//! patch that belongs to a permanent still on the battlefield (e.g. a copy of a merged creature
//! whose devour choice is open). Holding a reference on each distinct external store patch from
//! `FramePush` until `FramePop` keeps the patch alive even if the copied permanent's owner leaves
//! the game while the choice is open.

use core::mem::offset_of;

use super::ce::ADD_MADE;
use super::frame;
use super::moves::CREATE_PATCH;
use super::patch::{MAX_PATCHES, copy_val, patch_from_row};
use super::sets::REPLACE_KIND;
use crate::event::{Event, EventKind as K};
use crate::store::d07_replacement::ReplaceFrame;
use crate::zone::Cause;

/// Header flag of a packed `Replace` frame (`gx-core::control::replace::packed::PACKED`).
const PACKED: u8 = 1;
/// Packed header size in bytes: `first`, `w`, `asked`, `len` (four `u16`s).
const PACKED_HEAD: usize = 8;
/// Farthest back-reference distance in packed records (`BACK` in `packed.rs`).
const PACKED_BACK: usize = 15;

/// Bytes of one E-bit applied set of a `Replace` frame at slot count `s`.
const fn replace_set(s: usize) -> usize {
    (s / 4 / 8).next_multiple_of(4)
}

/// Byte offsets `(count_off, rows_off)` from the start of a `Replace` frame at slot count `s`.
const fn offsets(s: usize) -> (usize, usize) {
    let tail = offset_of!(ReplaceFrame, applied) + 2 * replace_set(s);
    let base = offset_of!(ReplaceFrame, decider);
    let count = tail + (offset_of!(ReplaceFrame, count) - base);
    let rows = tail + (offset_of!(ReplaceFrame, rows) - base);
    (count, rows)
}

#[inline]
fn set_bit(bits: &mut [u64; 4], id: u8) {
    if id != 0
        && let Some(w) = bits.get_mut(usize::from(id >> 6))
    {
        *w |= 1 << (id & 63);
    }
}

/// Whether `bits` has at least one patch id set.
#[inline]
pub fn any(bits: &[u64; 4]) -> bool {
    bits.iter().any(|&w| w != 0)
}

/// Unpacks the patch ids in `bits` into `out`, returning how many were written.
pub fn ids_from_bits(bits: [u64; 4], out: &mut [u8; MAX_PATCHES]) -> usize {
    let mut n = 0;
    for (wi, &word) in bits.iter().enumerate() {
        let mut w = word;
        while w != 0 {
            let b = w.trailing_zeros() as usize;
            let id = (wi * 64 + b) as u8;
            if id != 0
                && let Some(slot) = out.get_mut(n)
            {
                *slot = id;
                n += 1;
            }
            w &= w - 1;
        }
    }
    n
}

fn scan_event(ev: &Event, made: &mut [u64; 4], seen: &mut [u64; 4]) {
    match ev.event_kind() {
        Some(K::PatchAdd) => {
            if let Ok(id) = u8::try_from(ev.c()) {
                set_bit(made, id);
            }
            if let Some(p) = patch_from_row(ev) {
                set_bit(seen, p.parent);
            }
        }
        Some(K::CeAdd) if ev.b != 0 && ev.flags() & ADD_MADE == 0 => {
            set_bit(seen, copy_val::patch(ev.b));
        }
        Some(K::ZoneMove) if ev.cause == Cause::Create as u8 && ev.flags() & CREATE_PATCH != 0 => {
            set_bit(seen, copy_val::patch(ev.b));
        }
        _ => {}
    }
}

fn subtract_made(mut seen: [u64; 4], made: [u64; 4]) -> [u64; 4] {
    for (s, m) in seen.iter_mut().zip(made.iter()) {
        *s &= !*m;
    }
    seen
}

/// Byte cursor over either `&[u8]` (frame bytes) or `&[u16]` (body words of `FramePush`).
enum Bytes<'a> {
    Slice(&'a [u8]),
    Words(&'a [u16]),
}

impl Bytes<'_> {
    fn byte(&self, off: usize) -> Option<u8> {
        match self {
            Self::Slice(s) => s.get(off).copied(),
            Self::Words(w) => {
                let le = w.get(off / 2)?.to_le_bytes();
                le.get(off & 1).copied()
            }
        }
    }

    fn u16_at(&self, off: usize) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte(off)?, self.byte(off + 1)?]))
    }

    fn row_at(&self, off: usize) -> Option<[u8; 16]> {
        let mut out = [0u8; 16];
        for (i, dst) in out.iter_mut().enumerate() {
            *dst = self.byte(off + i)?;
        }
        Some(out)
    }
}

/// Scans a packed `Replace` frame's window rows and delta-coded records starting at byte `rows_off`.
#[cold]
#[inline(never)]
fn scan_packed(
    src: &Bytes<'_>,
    rows_off: usize,
    k: usize,
    made: &mut [u64; 4],
    seen: &mut [u64; 4],
) {
    let (Some(first), Some(w), Some(len)) = (
        src.u16_at(rows_off).map(usize::from),
        src.u16_at(rows_off + 2).map(usize::from),
        src.u16_at(rows_off + 6).map(usize::from),
    ) else {
        return;
    };
    if first.saturating_add(w) > k {
        return;
    }
    let win_off = rows_off + PACKED_HEAD;
    let rec_start = win_off + 16 * w;
    let rec_end = rec_start + len;
    let mut rec_pos = rec_start;
    let mut last = [[0u8; 16]; PACKED_BACK + 1];
    let mut j = 0usize;
    for i in 0..k {
        let row = if let Some(wi) = i.checked_sub(first).filter(|&wi| wi < w) {
            let Some(r) = src.row_at(win_off + 16 * wi) else {
                return;
            };
            r
        } else {
            let Some(r) = next_packed_row(src, &mut rec_pos, rec_end, &mut last, &mut j) else {
                return;
            };
            r
        };
        scan_event(&Event::from_bytes(&row), made, seen);
    }
}

fn next_packed_row(
    src: &Bytes<'_>,
    pos: &mut usize,
    end: usize,
    last: &mut [[u8; 16]; PACKED_BACK + 1],
    j: &mut usize,
) -> Option<[u8; 16]> {
    if pos.checked_add(3)? > end {
        return None;
    }
    let back = usize::from(src.byte(*pos)?);
    let bits = src.u16_at(*pos + 1)?;
    *pos += 3;
    if back > (*j).min(PACKED_BACK) {
        return None;
    }
    let mut row = match back {
        0 => [0u8; 16],
        _ => *last.get((*j - back) % (PACKED_BACK + 1))?,
    };
    for (b, slot) in row.iter_mut().enumerate() {
        if (bits >> b) & 1 != 0 {
            if *pos >= end {
                return None;
            }
            *slot = src.byte(*pos)?;
            *pos += 1;
        }
    }
    if let Some(dst) = last.get_mut(*j % (PACKED_BACK + 1)) {
        *dst = row;
    }
    *j += 1;
    Some(row)
}

/// External store patches referenced by the `Replace` frame at `at..at + size` in `frames`
/// (plain or packed). Empty for any other frame kind. Ask [`super::patch::any_live`] first: no patch is held
/// where none is in use.
#[cold]
#[inline(never)]
pub fn replace_frame_patches(slots_len: usize, frames: &[u8], at: usize, size: usize) -> [u64; 4] {
    if frames.get(at + frame::KIND) != Some(&REPLACE_KIND) {
        return [0; 4];
    }
    let Some(&flags) = frames.get(at + frame::FLAGS) else {
        return [0; 4];
    };
    if flags != 0 && flags != PACKED {
        return [0; 4];
    }
    let (count_off, rows_off) = offsets(slots_len);
    let Some(frame_bytes) = frames.get(at..at + size) else {
        return [0; 4];
    };
    let Some(cb) = frame_bytes
        .get(count_off..count_off + 2)
        .and_then(|b| <[u8; 2]>::try_from(b).ok())
    else {
        return [0; 4];
    };
    let k = usize::from(u16::from_le_bytes(cb));
    let (mut made, mut seen) = ([0u64; 4], [0u64; 4]);
    if flags == PACKED {
        scan_packed(
            &Bytes::Slice(frame_bytes),
            rows_off,
            k,
            &mut made,
            &mut seen,
        );
        return subtract_made(seen, made);
    }
    let Some(end) = rows_off.checked_add(k.saturating_mul(16)) else {
        return [0; 4];
    };
    let Some(slice) = frame_bytes.get(rows_off..end) else {
        return [0; 4];
    };
    for b in slice.as_chunks::<16>().0 {
        scan_event(&Event::from_bytes(b), &mut made, &mut seen);
    }
    subtract_made(seen, made)
}

/// External store patches referenced by the body words of a `Replace` frame being pushed
/// (plain `flags == 0` or packed `flags == 1`).
#[cold]
#[inline(never)]
pub(crate) fn replace_patches_words(slots_len: usize, flags: u8, body: &[u16]) -> [u64; 4] {
    if flags != 0 && flags != PACKED {
        return [0; 4];
    }
    let (count_off, rows_off) = offsets(slots_len);
    let count_w = (count_off - frame::HEADER) / 2;
    let rows_w = (rows_off - frame::HEADER) / 2;
    let Some(&k_u16) = body.get(count_w) else {
        return [0; 4];
    };
    let k = usize::from(k_u16);
    let (mut made, mut seen) = ([0u64; 4], [0u64; 4]);
    if flags == PACKED {
        scan_packed(
            &Bytes::Words(body),
            rows_off - frame::HEADER,
            k,
            &mut made,
            &mut seen,
        );
        return subtract_made(seen, made);
    }
    let Some(end_w) = rows_w.checked_add(k.saturating_mul(8)) else {
        return [0; 4];
    };
    let Some(slice) = body.get(rows_w..end_w) else {
        return [0; 4];
    };
    for chunk in slice.as_chunks::<8>().0 {
        let mut b = [0u8; 16];
        for (dst, &w) in b.as_chunks_mut::<2>().0.iter_mut().zip(chunk) {
            *dst = w.to_le_bytes();
        }
        scan_event(&Event::from_bytes(&b), &mut made, &mut seen);
    }
    subtract_made(seen, made)
}
