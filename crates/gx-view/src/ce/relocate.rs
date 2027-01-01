//! Entries that move with their card (06 "Incremental behaviour"): a search
//! redeal gives a hidden card another slot, and a characteristic-defining
//! ability (CR 604.3) works in every zone, so the card's `ce` entry has to name
//! that slot. A rebuild would write the same list but for the source, the
//! source's timestamp, and the order and effect numbers it renumbers
//! (`delta::same_entry`); [`relocate`] writes just those.
//!
//! The ground: such an entry applies to its own source and to nothing else (CR
//! 604.3, 613.3), so a slot's change of card moves no other object's
//! characteristics, and the card's own row goes with it
//! (`chars::adopt`).

use super::{NO_RECORD, count, entry, entry_from_bytes, entry_to_bytes, flag};
use crate::derive::{Buffer, Facts, View};
use gx_state::event::emit::ce_scope;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeEntry;

/// Cards with such an entry one redeal may move; a root with more pins them all.
pub const MOST: usize = 16;

/// Whether `e` goes with its source's card: a characteristic-defining part of a
/// static with no condition and no scope of its own.
fn rides(e: &CeEntry) -> bool {
    e.record == NO_RECORD && e.flags & flag::CDA != 0 && e.scope == ce_scope::NONE && e.reserve == 0
}

/// Calls `f` with each `ce` entry's source in `v`, and whether every entry of
/// that source goes with its card.
pub(crate) fn sources(v: &View<'_>, mut f: impl FnMut(u32, bool)) {
    for i in 0..count(v) {
        let Some(e) = entry(v, i) else { continue };
        let all = rides(&e)
            && (0..count(v))
                .filter_map(|k| entry(v, k))
                .all(|x| x.src != e.src || rides(&x));
        f(e.src, all);
    }
}

/// Gives every entry whose source is the first slot of a pair of `moves` the
/// second slot as its source, in the world `f` (a deal changes no timestamp or
/// incarnation, so the root's slots serve), and puts the list back in walk
/// order. Each such source is one [`sources`] called riding.
pub fn relocate<D: Buffer + ?Sized>(f: &Facts<'_>, d: &mut D, moves: &[(u16, u16)]) {
    let n = count(&d.view());
    let parts = d.parts();
    for b in parts
        .ce_entries
        .as_chunks_mut::<{ CeEntry::SIZE }>()
        .0
        .iter_mut()
        .take(n)
    {
        let mut e = entry_from_bytes(&b[..]);
        let mut pairs = moves.iter().filter(|_| e.record == NO_RECORD);
        let Some(&(_, to)) = pairs.find(|m| m.0 == e.src as u16) else {
            continue;
        };
        let Some(slot) = f.slots.get(usize::from(to)) else {
            continue;
        };
        e.src = ObjRef {
            slot: to,
            incarnation: slot.incarnation,
        }
        .to_u32();
        // The last of its layer whatever its timestamp stays so (`super::static_ts`).
        if e.ts != u32::MAX {
            e.ts = slot.timestamp;
        }
        b.copy_from_slice(&entry_to_bytes(&e));
    }
    super::build::sort(parts.ce_entries, n);
}
