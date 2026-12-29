//! `chars`' commit of one walked entry (06 "Data", "Incremental behaviour"):
//! the write, its generation and the owed marks it leaves.

use super::{cf, ch_flag, codec, diff, grants_at};
use crate::derive::{self, Refresh};
use gx_state::store::d06_layers::ChEntry;

const GEN_AT: usize = core::mem::offset_of!(ChEntry, r#gen);
const CHANGED_AT: usize = core::mem::offset_of!(ChEntry, changed);
const _: () = assert!(GEN_AT == 28 && CHANGED_AT == 30 && ChEntry::SIZE == 56);

/// Writes `r.work.walk[si]` as slot `si`'s entry when it differs; bumps `gen`
/// and the epoch on a wrap (06 "Data", D11). Returns whether a chars field
/// changed (a status-only change, a tap, returns false).
pub(super) fn commit(r: &mut Refresh<'_, '_, '_>, si: usize, keep_links: bool) -> bool {
    // The pool link is layer 6's cache, rewritten by `granted::commit` right
    // after this loop: keep the committed one so an unchanged list stays equal.
    if keep_links && let Some(w) = r.work.walk.get_mut(si) {
        let (head, count) = grants_at(r.parts.chars, si);
        w.spill = head;
        w.granted = count;
    }
    let work = r.work.walk.get(si).unwrap_or(&ChEntry::ZERO);
    let mut enc = codec::encode(work);
    let at = ChEntry::SIZE * si;
    // A full refresh rebuilds from zero: no prior bytes carry over (F13, D11).
    let old = if r.full {
        ChEntry::ZERO
    } else {
        // The codec is a bijection on the 56 bytes, so equal bytes outside
        // `gen`/`changed` (bytes 28..32) prove an unchanged entry without decoding.
        let old_b = r
            .parts
            .chars
            .get(at..)
            .and_then(|b| b.first_chunk::<{ ChEntry::SIZE }>())
            .copied()
            .unwrap_or([0; ChEntry::SIZE]);
        enc[GEN_AT..CHANGED_AT + 2].copy_from_slice(&old_b[GEN_AT..CHANGED_AT + 2]);
        if enc == old_b {
            return false;
        }
        codec::decode(&old_b)
    };
    let changed = diff(&old, work);
    // A host whose status moved (a tap) re-tests its attachments' enchant
    // filter in `sba_cand` (CR 702.5a, 704.5m): the slot counts as moved.
    let moved = changed != 0
        || (old.signature != work.signature
            && r.facts.slots.get(si).is_some_and(|s| s.attach_head != 0)
            && r.prog.has_enchant_filters());
    let (g, wrapped) = old.r#gen.overflowing_add(1);
    let new_gen = if wrapped { 0 } else { g };
    enc[GEN_AT..GEN_AT + 2].copy_from_slice(&new_gen.to_le_bytes());
    enc[CHANGED_AT..CHANGED_AT + 2].copy_from_slice(&changed.to_le_bytes());
    if wrapped {
        r.parts.dr.bump_view(derive::CHARS_EPOCH);
    }
    if let Some(dst) = r
        .parts
        .chars
        .get_mut(at..)
        .and_then(|x| x.first_chunk_mut::<{ ChEntry::SIZE }>())
    {
        *dst = enc;
    }
    // A chars field moved: `sba_cand` re-tests the slot (09); a status-only
    // change (a tap) moves none.
    if moved && !r.full {
        r.parts.dr.set_chars_moved(si);
    }
    // The indexes read `LOST_ALL` and the copy value (which face's
    // abilities, `ability_face`): a slot whose either moved is owed to both
    // (06 "Incremental behaviour"). A refresh from zero owes every slot.
    if (old.flags ^ work.flags) & ch_flag::LOST_ALL != 0 || old.copy != work.copy {
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_owed(which, si);
        }
    }
    // `repl_index` keeps which seats can't lose, of the sources' controllers (CR 104.3a, 109.5).
    if changed & cf::CHARS_CONTROLLER != 0 {
        r.parts.dr.set_owed(crate::repl_index::OWED, si);
    }
    moved
}
