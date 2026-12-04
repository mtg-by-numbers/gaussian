//! `gx-view::chars::codec`: one slot's 48-byte `chars` entry, read and written
//! at its generated offsets (06-ch-entry); moved out of `chars.rs` by Seams 3,
//! no change.

use crate::derive::View;
use gx_state::store::d06_layers::ChEntry;

/// The `flags` byte of slot `slot`'s entry in `b` alone, at its generated
/// offset (06-ch-entry), without decoding the other 47 bytes: the index
/// refreshes read only `LOST_ALL` (CR 613.1f). 0 past the end, as [`entry_at`].
pub(crate) fn flags_at(b: &[u8], slot: usize) -> u8 {
    b.get(ChEntry::SIZE * slot + core::mem::offset_of!(ChEntry, flags))
        .copied()
        .unwrap_or(0)
}

/// The layer-2 `controller` nibble of slot `slot`'s entry alone, at its
/// generated offset (06-ch-entry), without decoding the other 47 bytes:
/// `control::follow::sync` reads only this field (CR 613.1b). Same `None`
/// rules as [`get`](super::get).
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
/// generated offsets (06-ch-entry), without decoding the other 46 bytes:
/// the granted-trigger pool's readers (CR 113.10) look at these two fields
/// and nothing else. `(0, 0)` past the end, as [`entry_at`].
pub(crate) fn grants_at(b: &[u8], slot: usize) -> (u16, u8) {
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

pub(crate) fn entry_at(b: &[u8], slot: usize) -> ChEntry {
    let at = ChEntry::SIZE * slot;
    let Some(x) = b.get(at..at + ChEntry::SIZE) else {
        return ChEntry::ZERO;
    };
    let byte = |i: usize| x.get(i).copied().unwrap_or(0);
    let u16_at = |i: usize| u16::from_le_bytes([byte(i), byte(i + 1)]);
    let u32_at = |i: usize| u32::from_le_bytes([byte(i), byte(i + 1), byte(i + 2), byte(i + 3)]);
    let mut e = ChEntry::ZERO;
    for (k, d) in e.signature.iter_mut().enumerate() {
        *d = byte(k);
    }
    let mut at = 16;
    let mut next = |n: usize| {
        let a = at;
        at += n;
        a
    };
    e.copy = u32_at(next(4));
    e.name = u32_at(next(4));
    e.power = u16_at(next(2)) as i16;
    e.toughness = u16_at(next(2)) as i16;
    e.r#gen = u16_at(next(2));
    e.changed = u16_at(next(2));
    for s in &mut e.subtypes {
        *s = u16_at(next(2));
    }
    e.spill = u16_at(next(2));
    let i = next(6);
    e.mana_value = byte(i);
    e.bits_controller = byte(i + 1);
    e.flags = byte(i + 2);
    e.text_map = byte(i + 3);
    e.granted = byte(i + 4);
    e.protection = byte(i + 5);
    e
}

pub(super) fn put_entry(b: &mut [u8], slot: usize, e: &ChEntry) {
    let at = ChEntry::SIZE * slot;
    let Some(x) = b.get_mut(at..at + ChEntry::SIZE) else {
        return;
    };
    let mut w = Vec48 { b: x, at: 0 };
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
}

struct Vec48<'a> {
    b: &'a mut [u8],
    at: usize,
}
impl Vec48<'_> {
    fn put(&mut self, x: &[u8]) {
        if let Some(d) = self.b.get_mut(self.at..self.at + x.len()) {
            d.copy_from_slice(x);
        }
        self.at += x.len();
    }
}
