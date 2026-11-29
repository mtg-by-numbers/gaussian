//! `ce`'s comparison of the entry list a refresh built with the one `chars`
//! last walked: which static entries were added (and what they can reach), and
//! whether anything else moved (06 "Incremental behaviour").

use super::{CeEntry, NO_RECORD, entry_from_bytes, flag, head, u16_at, u32_at};
use crate::derive::Refresh;

/// Bytes of the delta set at the largest layout (S/8 at eight seats).
pub(super) const DELTA_MAX: usize = gx_state::store::n8::S / 8;

/// Whether two encoded entries are the same entry: every byte but the
/// index (`order`, bytes 20 to 22) and the dense effect id (28 to 30), which
/// a rebuild renumbers.
fn same_entry(a: &[u8], b: &[u8]) -> bool {
    a.len() == CeEntry::SIZE
        && b.len() == CeEntry::SIZE
        && a.get(..20) == b.get(..20)
        && a.get(22..28) == b.get(22..28)
        && a.get(30..) == b.get(30..)
}

/// The walk-order key of an encoded entry: layer, non-CDA, timestamp.
fn order_key(b: &[u8]) -> (u8, u8, u32) {
    let flags = b.get(24).copied().unwrap_or(0);
    (
        b.get(15).copied().unwrap_or(0),
        (flags & flag::CDA == 0) as u8,
        u32_at(b, 4),
    )
}

/// The slot sets a comparison fills: the reach of added entries, the sources
/// of added entries, and the sources of entries that stayed.
struct Sets {
    delta: [u8; DELTA_MAX],
    added: [u8; DELTA_MAX],
    kept: [u8; DELTA_MAX],
}

impl Sets {
    const ADDED: bool = true;
    const KEPT: bool = false;

    fn put(&mut self, which: bool, si: usize) {
        let set = if which {
            &mut self.added
        } else {
            &mut self.kept
        };
        if let Some(b) = set.get_mut(si / 8) {
            *b |= 1 << (si % 8);
        }
    }
}

/// How the new entry list differs from the old one `chars` walked.
pub(super) enum Diff {
    /// The same entries (effect ids may have shifted).
    Same,
    /// Only static entries were added; their reach went to the delta set.
    Added,
    /// An entry went, a record entry came, or the order is ambiguous.
    Wide,
}

fn entry_at_bytes(b: &[u8], i: usize) -> &[u8] {
    b.get(CeEntry::SIZE * i..CeEntry::SIZE * (i + 1))
        .unwrap_or(&[])
}

/// Marks in `delta` the slots static entry `e` newly reaches: its source for
/// a self or characteristic-defining part, else every battlefield slot.
fn reach_of(r: &Refresh<'_, '_, '_>, e: &CeEntry, delta: &mut [u8; DELTA_MAX]) {
    let Some(p) = r.prog.part(e.routine, e.part) else {
        return;
    };
    let mut set = |si: usize| {
        if let Some(b) = delta.get_mut(si / 8) {
            *b |= 1 << (si % 8);
        }
    };
    if p.filter.self_only || p.cda {
        set(e.src as u16 as usize);
        return;
    }
    let f = r.facts;
    for &si in gx_state::zone::segment(f.order, f.zones, f.index, gx_state::zone::battlefield(f.n))
    {
        set(usize::from(si));
    }
}

/// Compares the old entries with the new ones, both in walk order, writing
/// the reach of added static entries into `delta`. Survivors keep their
/// relative order (effect ids follow record then slot order), so a mismatch
/// is an addition when the new entry sorts strictly before the old one, and
/// anything else is [`Diff::Wide`].
fn diff_entries(
    r: &Refresh<'_, '_, '_>,
    old: &[u8],
    old_n: usize,
    new: &[u8],
    new_n: usize,
    sets: &mut Sets,
) -> Diff {
    let (mut i, mut added) = (0, false);
    for j in 0..new_n {
        let n = entry_at_bytes(new, j);
        let src = u32_at(n, 0) as u16 as usize;
        if i < old_n && same_entry(entry_at_bytes(old, i), n) {
            sets.put(Sets::KEPT, src);
            i += 1;
            continue;
        }
        let before = i < old_n && order_key(n) < order_key(entry_at_bytes(old, i));
        let record = u16_at(n, 16) != NO_RECORD;
        if (!before && i < old_n) || record {
            return Diff::Wide;
        }
        reach_of(r, &entry_from_bytes(n), &mut sets.delta);
        sets.put(Sets::ADDED, src);
        added = true;
    }
    match (i == old_n, added) {
        (false, _) => Diff::Wide,
        (true, true) => Diff::Added,
        (true, false) => Diff::Same,
    }
}

/// [`diff_entries`] over the old list and the new one beside it, and, for
/// added statics, the header's sets brought up to date.
pub(super) fn compare(r: &mut Refresh<'_, '_, '_>, old_n: usize, n: usize) -> Diff {
    let mut sets = Sets {
        delta: [0; DELTA_MAX],
        added: [0; DELTA_MAX],
        kept: [0; DELTA_MAX],
    };
    let (old, new) = r.parts.ce_entries.split_at(CeEntry::SIZE * old_n);
    let diff = diff_entries(r, old, old_n, new, n, &mut sets);
    if matches!(diff, Diff::Added) {
        let s = r.parts.dr.s;
        let dlen = (s / 8).min(DELTA_MAX);
        let o = &mut *r.parts.ce_orders;
        if let Some(d) = o.get_mut(head::DELTA..head::DELTA + dlen) {
            for (x, y) in d.iter_mut().zip(sets.delta) {
                *x |= y;
            }
        }
        // Sources whose every entry is new: an object's statics, none kept.
        if let Some(d) = o.get_mut(head::DELTA + s / 8..head::DELTA + s / 8 + dlen) {
            for ((x, a), k) in d.iter_mut().zip(sets.added).zip(sets.kept) {
                *x |= a & !k;
            }
        }
    }
    diff
}
