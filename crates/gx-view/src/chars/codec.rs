//! `gx-view::chars::codec`: one slot's 56-byte `chars` entry, read and written
//! at its generated offsets (06-ch-entry); moved out of `chars.rs` by Seams 3,
//! no change.

use crate::derive::View;
use gx_state::store::d06_layers::ChEntry;

/// The 7-byte subset of [`ChEntry`] fields checked by `sba_cand`'s fast path
/// for unremarkable battlefield permanents, read without decoding the full
/// 56-byte row or its 8-element subtype array.
#[derive(Clone, Copy, Debug)]
pub struct SbaFields {
    pub types: u16,
    pub supertypes: u8,
    pub toughness: i16,
    pub flags: u8,
    pub granted: u8,
}

/// Slot `slot`'s SBA-relevant fields from `v.chars` alone, without decoding
/// the full 56-byte [`ChEntry`]. Same `None` rules as [`get`](super::get).
#[inline(always)]
pub fn sba_fields(v: &View<'_>, slot: usize) -> Option<SbaFields> {
    if slot >= v.s {
        return None;
    }
    const TYPES_AT: usize =
        core::mem::offset_of!(ChEntry, signature) + (super::sig::TYPES as usize / 8);
    const SUPER_AT: usize =
        core::mem::offset_of!(ChEntry, signature) + (super::sig::SUPER as usize / 8);
    const _: () = assert!(
        super::sig::TYPES.is_multiple_of(8)
            && super::sig::SUPER.is_multiple_of(8)
            && core::mem::offset_of!(ChEntry, toughness) == 26
            && core::mem::offset_of!(ChEntry, flags) == 52
            && core::mem::offset_of!(ChEntry, granted) == 54
    );
    let at = ChEntry::SIZE * slot;
    let x = v
        .chars
        .get(at..)
        .and_then(|s| s.first_chunk::<{ ChEntry::SIZE }>())?;
    Some(SbaFields {
        types: u16::from_le_bytes([x[TYPES_AT], x[TYPES_AT + 1]]),
        supertypes: x[SUPER_AT],
        toughness: i16::from_le_bytes([x[26], x[27]]),
        flags: x[52],
        granted: x[54],
    })
}

/// The subset of [`ChEntry`] fields read by `gx-encode::SeatView::object`,
/// decoded directly from the 56-byte row without decoding the other fields.
#[derive(Clone, Copy, Debug, Default)]
pub struct ViewFields {
    pub types: u16,
    pub keywords: u64,
    pub colours: u8,
    pub power: i16,
    pub toughness: i16,
    pub mana_value: u8,
    /// A rule makes it assign combat damage by its toughness (CR 510.1c).
    pub by_toughness: bool,
}

/// Slot `slot`'s view-relevant fields from `v.chars` alone, without decoding
/// the full 56-byte [`ChEntry`]. Same `None` rules as [`get`](super::get).
#[inline(always)]
pub fn view_fields(v: &View<'_>, slot: usize) -> Option<ViewFields> {
    if slot >= v.s {
        return None;
    }
    let at = ChEntry::SIZE * slot;
    let x = v
        .chars
        .get(at..)
        .and_then(|s| s.first_chunk::<{ ChEntry::SIZE }>())?;
    let sig = u128::from_le_bytes([
        x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7], x[8], x[9], x[10], x[11], x[12], x[13],
        x[14], x[15],
    ]);
    Some(ViewFields {
        types: super::field(sig, super::sig::TYPES, 16) as u16,
        keywords: super::field(sig, super::sig::KEYWORDS, 48),
        colours: super::field(sig, super::sig::COLOURS, 8) as u8,
        power: i16::from_le_bytes([x[24], x[25]]),
        toughness: i16::from_le_bytes([x[26], x[27]]),
        mana_value: x[50],
        by_toughness: super::rules::toughness_bit(sig),
    })
}

/// The 16-byte signature word of slot `slot` alone, without decoding the other
/// 40 bytes of [`ChEntry`]. Same `None` rules as [`get`](super::get).
#[inline]
pub fn sig_at(v: &View<'_>, slot: usize) -> Option<u128> {
    if slot >= v.s {
        return None;
    }
    let b = v
        .chars
        .get(ChEntry::SIZE * slot..)
        .and_then(|s| s.first_chunk::<16>())?;
    Some(u128::from_le_bytes(*b))
}

/// The `flags` byte of slot `slot`'s entry in `b` alone, at its generated
/// offset (06-ch-entry), without decoding the other 55 bytes: the index
/// refreshes read only `LOST_ALL` (CR 613.1f). 0 past the end, as [`entry_at`].
#[inline]
pub fn flags_at(b: &[u8], slot: usize) -> u8 {
    b.get(ChEntry::SIZE * slot + core::mem::offset_of!(ChEntry, flags))
        .copied()
        .unwrap_or(0)
}

/// The layer-2 `controller` nibble of slot `slot`'s entry alone, at its
/// generated offset (06-ch-entry), without decoding the other 55 bytes:
/// `control::follow::sync` reads only this field (CR 613.1b). Same `None`
/// rules as [`get`](super::get).
#[inline]
pub fn controller_at(v: &View<'_>, slot: usize) -> Option<u8> {
    if slot >= v.s {
        return None;
    }
    let at = ChEntry::SIZE * slot;
    let b = v
        .chars
        .get(at..at + ChEntry::SIZE)
        .and_then(|x| x.get(core::mem::offset_of!(ChEntry, bits_controller)))
        .copied()
        .unwrap_or(0);
    let mut e = ChEntry::ZERO;
    e.bits_controller = b;
    Some(e.controller())
}

/// Slot `slot`'s `spill` head and `granted` count from `b` alone, at their
/// generated offsets (06-ch-entry), without decoding the other 54 bytes:
/// the granted-trigger pool's readers (CR 113.10) look at these two fields
/// and nothing else. `(0, 0)` past the end, as [`entry_at`].
#[inline]
pub fn grants_at(b: &[u8], slot: usize) -> (u16, u8) {
    let at = ChEntry::SIZE * slot;
    let Some(x) = b.get(at..at + ChEntry::SIZE) else {
        return (0, 0);
    };
    let head = core::mem::offset_of!(ChEntry, spill);
    let count = core::mem::offset_of!(ChEntry, granted);
    let lo = x.get(head).copied().unwrap_or(0);
    let hi = x.get(head + 1).copied().unwrap_or(0);
    (
        u16::from_le_bytes([lo, hi]),
        x.get(count).copied().unwrap_or(0),
    )
}

/// The zone byte of slot `slot`'s entry in `b` alone (1-byte load, 0 past the end).
#[inline]
pub(super) fn zone_at(b: &[u8], slot: usize) -> u8 {
    const AT: usize = core::mem::offset_of!(ChEntry, signature) + (super::sig::ZONE as usize / 8);
    const _: () = assert!(super::sig::ZONE.is_multiple_of(8));
    b.get(ChEntry::SIZE * slot + AT).copied().unwrap_or(0)
}

/// Slot `slot`'s power (`!tough`) or toughness (`tough`), 0 for noncreatures
/// (CR 208.3, 208.5), reading 4 bytes instead of decoding 56.
#[inline]
pub(super) fn size_at(v: &View<'_>, slot: usize, tough: bool) -> Option<i16> {
    if slot >= v.s {
        return None;
    }
    const TYPES_AT: usize =
        core::mem::offset_of!(ChEntry, signature) + (super::sig::TYPES as usize / 8);
    const _: () = assert!(
        super::sig::TYPES.is_multiple_of(8)
            && core::mem::offset_of!(ChEntry, power) == 24
            && core::mem::offset_of!(ChEntry, toughness) == 26
    );
    let at = ChEntry::SIZE * slot;
    let Some(x) = v
        .chars
        .get(at..)
        .and_then(|s| s.first_chunk::<{ ChEntry::SIZE }>())
    else {
        return Some(0);
    };
    let types = u16::from_le_bytes([x[TYPES_AT], x[TYPES_AT + 1]]);
    // Engine point (CR 301.7a): wrong, a noncreature artifact has the size it
    // prints (artifact is 02-signature bit 0).
    if types & super::CREATURE == 0
        && !((gx_state::mutant::LIVE && gx_state::mutant::on("noncreature-artifact-has-size"))
            && types & 1 != 0)
    {
        return Some(0);
    }
    let bytes = if tough {
        [x[26], x[27]]
    } else {
        [x[24], x[25]]
    };
    Some(i16::from_le_bytes(bytes))
}

/// Slot `slot`'s `gen` field alone (2-byte load, 0 past the end).
#[inline]
pub(super) fn gen_at(v: &View<'_>, slot: usize) -> u16 {
    if slot >= v.s {
        return 0;
    }
    const AT: usize = core::mem::offset_of!(ChEntry, r#gen);
    let base = ChEntry::SIZE * slot + AT;
    v.chars
        .get(base..)
        .and_then(|s| s.first_chunk::<2>())
        .map_or(0, |b| u16::from_le_bytes(*b))
}

#[inline]
pub fn entry_at(b: &[u8], slot: usize) -> ChEntry {
    let at = ChEntry::SIZE * slot;
    match b
        .get(at..)
        .and_then(|x| x.first_chunk::<{ ChEntry::SIZE }>())
    {
        Some(x) => decode(x),
        None => ChEntry::ZERO,
    }
}

/// The entry the 56 bytes `x` hold, at the generated offsets (06-ch-entry).
/// Every byte is one field's, so `decode` and [`encode`] are inverse:
/// two entries are equal exactly when their encodings are.
#[inline]
pub(super) fn decode(x: &[u8; ChEntry::SIZE]) -> ChEntry {
    let mut signature = [0u8; 16];
    signature.copy_from_slice(&x[..16]);
    let mut subtypes = [0u16; 8];
    for (dst, ch) in subtypes.iter_mut().zip(x[32..48].as_chunks::<2>().0) {
        *dst = u16::from_le_bytes(*ch);
    }
    ChEntry {
        signature,
        copy: u32::from_le_bytes([x[16], x[17], x[18], x[19]]),
        name: u32::from_le_bytes([x[20], x[21], x[22], x[23]]),
        power: i16::from_le_bytes([x[24], x[25]]),
        toughness: i16::from_le_bytes([x[26], x[27]]),
        r#gen: u16::from_le_bytes([x[28], x[29]]),
        changed: u16::from_le_bytes([x[30], x[31]]),
        subtypes,
        spill: u16::from_le_bytes([x[48], x[49]]),
        mana_value: x[50],
        bits_controller: x[51],
        flags: x[52],
        text_map: x[53],
        granted: x[54],
        protection: x[55],
    }
}

// The literal offsets `decode` reads are the generated ones (06-ch-entry).
const _: () = assert!(core::mem::offset_of!(ChEntry, spill) == 48 && ChEntry::SIZE == 56);

/// The 56 bytes of entry `e` at the generated offsets (06-ch-entry).
#[inline]
pub(super) fn encode(e: &ChEntry) -> [u8; ChEntry::SIZE] {
    let mut x = [0u8; ChEntry::SIZE];
    x[..16].copy_from_slice(&e.signature);
    x[16..20].copy_from_slice(&e.copy.to_le_bytes());
    x[20..24].copy_from_slice(&e.name.to_le_bytes());
    x[24..26].copy_from_slice(&e.power.to_le_bytes());
    x[26..28].copy_from_slice(&e.toughness.to_le_bytes());
    x[28..30].copy_from_slice(&e.r#gen.to_le_bytes());
    x[30..32].copy_from_slice(&e.changed.to_le_bytes());
    for (dst, s) in x[32..48].as_chunks_mut::<2>().0.iter_mut().zip(e.subtypes) {
        *dst = s.to_le_bytes();
    }
    x[48..50].copy_from_slice(&e.spill.to_le_bytes());
    x[50] = e.mana_value;
    x[51] = e.bits_controller;
    x[52] = e.flags;
    x[53] = e.text_map;
    x[54] = e.granted;
    x[55] = e.protection;
    x
}

pub(super) fn put_entry(b: &mut [u8], slot: usize, e: &ChEntry) {
    let at = ChEntry::SIZE * slot;
    if let Some(x) = b
        .get_mut(at..)
        .and_then(|x| x.first_chunk_mut::<{ ChEntry::SIZE }>())
    {
        *x = encode(e);
    }
}

/// Slot `slot`'s entry bytes in `b`, zero past the end (as [`entry_at`]).
pub(super) fn bytes_at(b: &[u8], slot: usize) -> [u8; ChEntry::SIZE] {
    b.get(ChEntry::SIZE * slot..)
        .and_then(|x| x.first_chunk::<{ ChEntry::SIZE }>())
        .copied()
        .unwrap_or([0; ChEntry::SIZE])
}

/// The `gen` and `changed` bytes: the entry's history, which one buffer's
/// past writes and a row moved from another buffer keeps (`adopt_row`).
const HISTORY: core::ops::Range<usize> =
    core::mem::offset_of!(ChEntry, r#gen)..core::mem::offset_of!(ChEntry, changed) + 2;

/// Copies `from`'s `gen` and `changed` bytes into `to`.
pub(super) fn copy_history(from: &[u8; ChEntry::SIZE], to: &mut [u8; ChEntry::SIZE]) {
    if let (Some(t), Some(f)) = (to.get_mut(HISTORY), from.get(HISTORY)) {
        t.copy_from_slice(f);
    }
}

/// Writes `gen` and `changed` into `x` at their offsets, as [`encode`] does.
pub(super) fn set_history(x: &mut [u8; ChEntry::SIZE], r#gen: u16, changed: u16) {
    let g = core::mem::offset_of!(ChEntry, r#gen);
    let c = core::mem::offset_of!(ChEntry, changed);
    if let Some(b) = x.get_mut(g..g + 2) {
        b.copy_from_slice(&r#gen.to_le_bytes());
    }
    if let Some(b) = x.get_mut(c..c + 2) {
        b.copy_from_slice(&changed.to_le_bytes());
    }
}

/// Writes the entry bytes `x` as slot `slot`'s entry; nothing past the end (as
/// [`put_entry`]).
pub(super) fn put_bytes(b: &mut [u8], slot: usize, x: &[u8; ChEntry::SIZE]) {
    if let Some(d) = b
        .get_mut(ChEntry::SIZE * slot..)
        .and_then(|d| d.first_chunk_mut::<{ ChEntry::SIZE }>())
    {
        *d = *x;
    }
}
