//! `chars`' commit of one walked entry (06 "Data", "Incremental behaviour"):
//! the write, its generation and the owed marks it leaves.

use super::{ch_flag, codec, diff, put_entry};
use crate::derive::{self, Refresh};
use gx_state::store::d06_layers::ChEntry;

/// Writes `work` as slot `si`'s entry when it differs; bumps `gen` and the
/// epoch on a wrap (06 "Data", D11). Returns whether a chars field changed
/// (a status-only change, a tap, returns false).
pub(super) fn commit(r: &mut Refresh<'_, '_, '_>, si: usize, work: &ChEntry) -> bool {
    // A full refresh rebuilds from zero: no prior bytes carry over (F13, D11).
    let old = if r.full {
        ChEntry::ZERO
    } else {
        // The committed bytes, compared before they are decoded: the codec
        // is a bijection on the 56 bytes (every byte is one field's), so
        // equal encodings are equal entries, and an unchanged entry (most
        // of a wide walk's members) decodes nothing.
        let at = ChEntry::SIZE * si;
        let old_b = r
            .parts
            .chars
            .get(at..)
            .and_then(|b| b.first_chunk::<{ ChEntry::SIZE }>())
            .copied()
            .unwrap_or([0; ChEntry::SIZE]);
        let mut same = *work;
        let u16_of = |i: usize| {
            old_b
                .get(i..)
                .and_then(|b| b.first_chunk::<2>())
                .map_or(0, |b| u16::from_le_bytes(*b))
        };
        same.r#gen = u16_of(core::mem::offset_of!(ChEntry, r#gen));
        same.changed = u16_of(core::mem::offset_of!(ChEntry, changed));
        if codec::encode(&same) == old_b {
            return false;
        }
        codec::decode(&old_b)
    };
    let mut new = *work;
    new.r#gen = old.r#gen;
    new.changed = old.changed;
    let changed = diff(&old, &new);
    // A host whose status moved (a tap) re-tests its attachments' enchant
    // filter in `sba_cand` (CR 702.5a, 704.5m): the slot counts as moved.
    let moved = changed != 0
        || (old.signature != new.signature
            && r.facts.slots.get(si).is_some_and(|s| s.attach_head != 0)
            && r.prog.has_enchant_filters());
    let (g, wrapped) = old.r#gen.overflowing_add(1);
    new.r#gen = if wrapped { 0 } else { g };
    new.changed = changed;
    if wrapped {
        r.parts.dr.bump_view(derive::CHARS_EPOCH);
    }
    put_entry(r.parts.chars, si, &new);
    // A chars field moved: `sba_cand` re-tests the slot (09); a status-only
    // change (a tap) moves none.
    if moved && !r.full {
        r.parts.dr.set_chars_moved(si);
    }
    // The indexes read `LOST_ALL` and the copy value (which face's
    // abilities, `ability_face`): a slot whose either moved is owed to both
    // (06 "Incremental behaviour"). A refresh from zero owes every slot.
    if (old.flags ^ new.flags) & ch_flag::LOST_ALL != 0 || old.copy != new.copy {
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_owed(which, si);
        }
    }
    moved
}
