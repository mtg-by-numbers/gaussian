//! `gx-view::chars::codec`: one slot's 56-byte `chars` entry, read and written
//! at its generated offsets (06-ch-entry); moved out of `chars.rs` by Seams 3,
//! no change.

use crate::derive::View;
use gx_state::store::d06_layers::ChEntry;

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
    let at = |i: usize| x.get(i..).unwrap_or(&[]);
    let u16_at = |i: usize| {
        at(i)
            .first_chunk::<2>()
            .map_or(0, |b| u16::from_le_bytes(*b))
    };
    let u32_at = |i: usize| {
        at(i)
            .first_chunk::<4>()
            .map_or(0, |b| u32::from_le_bytes(*b))
    };
    let byte = |i: usize| x.get(i).copied().unwrap_or(0);
    let mut signature = [0u8; 16];
    if let Some(sig) = x.first_chunk::<16>() {
        signature = *sig;
    }
    ChEntry {
        signature,
        copy: u32_at(16),
        name: u32_at(20),
        // Fits: power and toughness are i16 (clamped, #3015) stored as u16, read back bit for bit.
        power: u16_at(24) as i16,
        // Fits: as for power, an i16 stored as a u16.
        toughness: u16_at(26) as i16,
        r#gen: u16_at(28),
        changed: u16_at(30),
        subtypes: core::array::from_fn(|k| u16_at(32 + 2 * k)),
        spill: u16_at(48),
        mana_value: byte(50),
        bits_controller: byte(51),
        flags: byte(52),
        text_map: byte(53),
        granted: byte(54),
        protection: byte(55),
    }
}

// The literal offsets `decode` reads are the generated ones (06-ch-entry).
const _: () = assert!(core::mem::offset_of!(ChEntry, spill) == 48 && ChEntry::SIZE == 56);

/// The 56 bytes of entry `e` at the generated offsets (06-ch-entry).
pub(super) fn encode(e: &ChEntry) -> [u8; ChEntry::SIZE] {
    let mut x = [0u8; ChEntry::SIZE];
    let mut w = EntryWriter { b: &mut x, at: 0 };
    w.put(&e.signature);
    w.put(&e.copy.to_le_bytes());
    w.put(&e.name.to_le_bytes());
    w.put(&e.power.to_le_bytes());
    w.put(&e.toughness.to_le_bytes());
    w.put(&e.r#gen.to_le_bytes());
    w.put(&e.changed.to_le_bytes());
    for s in e.subtypes {
        w.put(&s.to_le_bytes());
    }
    w.put(&e.spill.to_le_bytes());
    w.put(&[
        e.mana_value,
        e.bits_controller,
        e.flags,
        e.text_map,
        e.granted,
        e.protection,
    ]);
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

struct EntryWriter<'a> {
    b: &'a mut [u8],
    at: usize,
}
impl EntryWriter<'_> {
    fn put(&mut self, x: &[u8]) {
        if let Some(d) = self.b.get_mut(self.at..self.at + x.len()) {
            d.copy_from_slice(x);
        }
        self.at += x.len();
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
