//! `repl_index`'s refresh (07 "Incremental behaviour"): the quiet test,
//! then a rebuild over the slots and the shield rows when it fails.

use super::{
    Build, Layout, NIL, SLOT_INPUTS, commander, commander_here, entry_of, put_u16, shield_def,
    stub, u16_at,
};
use crate::derive::{self, DeriveError, Facts, Refresh};
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};

/// This view's owed set (gx-state `OWED_READS`).
const OWED: usize = 1;

/// derive's refresh: a full rebuild over the slots and the shield rows.
/// Returns the slots re-tested; a region of the wrong length is
/// [`DeriveError::Mismatch`] (F4).
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let s = r.facts.slots.len();
    let lay = Layout::of(r.parts.repl_index.len(), s).ok_or(DeriveError::Mismatch)?;
    if quiet(r, lay) {
        r.parts.dr.take_slots(r.take_slot);
        for seat in 0..r.facts.n {
            r.parts.dr.take_seat(seat, r.take_seat);
        }
        r.parts.dr.clear_owed(OWED);
        return Ok(0);
    }
    let seen = derive::seen_sum(&r.parts.dr, SEEN_FACETS);
    let n = rebuild(r, lay)?;
    derive::set_view_generation(&mut r.parts.dr, derive::REPL_SEEN, seen);
    r.parts.dr.clear_owed(OWED);
    Ok(n)
}

fn rebuild(r: &mut Refresh<'_, '_, '_>, lay: Layout) -> Result<u32, DeriveError> {
    let facts = r.facts;
    let s = facts.slots.len();
    r.parts.repl_index.fill(0);
    // Every per-object head and entry link starts at NIL (0xFFFF: both bytes
    // 0xFF), filled a range at a time.
    const _: () = assert!(NIL == 0xFFFF);
    for (at, n) in [(lay.by_object(), s), (lay.next(), lay.e)] {
        if let Some(x) = r.parts.repl_index.get_mut(at..at + 2 * n) {
            x.fill(0xFF);
        }
    }
    let bf = zone::battlefield(facts.n);
    let mut b = Build {
        buf: r.parts.repl_index,
        lay,
        n: 0,
        kinds: 0,
        zq: 0,
    };
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let ch = &*r.parts.chars;
    // 903.9b is tested per slot only in a game that can hold a commander
    // (the format names one, or a seat has designated one): one test per
    // rebuild otherwise (W5-8).
    let commanders = commander::game_has(facts);
    for (si, slot) in facts.slots.iter().take(facts.slot_high).enumerate() {
        // An object that lost all its abilities in layer 6 offers no
        // replacement (CR 613.1f, 614.4; REVIEW-main F8).
        let lost = || crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL != 0;
        if slot.zone == bf && slot.status & hidden == 0 && !lost() {
            let src = ObjRef {
                slot: si as u16,
                incarnation: slot.incarnation,
            }
            .to_u32();
            for def in stub::defs(slot.card) {
                b.add(&entry_of(def, src, NIL), def.zq, Some(si))?;
            }
        }
        // 903.9b: a commander's rules entry (one byte test per slot, in a
        // game with commanders).
        if commanders && commander_here(slot, facts.n) {
            commander::add(&mut b, slot, si)?;
        }
    }
    for (row, sh) in facts.shields.iter().enumerate() {
        let free = facts
            .shields_free
            .get(row / 32)
            .is_none_or(|w| w & (1 << (row % 32)) != 0);
        if !free && sh.remaining != 0 {
            b.add(&entry_of(&shield_def(), sh.recipient, row as u16), 0, None)?;
        }
    }
    let (kinds, zq) = (b.kinds, b.zq);
    if let Some(x) = r.parts.repl_index.get_mut(lay.kinds()..lay.kinds() + 16) {
        x.copy_from_slice(&kinds.to_le_bytes());
    }
    put_u16(r.parts.repl_index, lay.zq(), zq);
    r.parts.dr.take_slots(r.take_slot);
    for seat in 0..facts.n {
        r.parts.dr.take_seat(seat, r.take_seat);
    }
    Ok(s as u32)
}

/// The store-wide input [`derive::REPL_SEEN`] sums: the shield rows. The
/// effect set (`CE`, a stamp-only input) is in every zone move's write-set
/// and changes no entry the rebuild writes, so it is not summed.
const SEEN_FACETS: FacetSet = facet::SHIELDS;

/// Whether slot `si` is a source a rebuild would list: on the battlefield,
/// not phased out or face down, not stripped of its abilities (layer 6),
/// with at least one replacement definition; or a commander outside the
/// command zone, which carries the 903.9b rules entry.
fn lists(facts: &Facts<'_>, chars: &[u8], si: usize) -> bool {
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    facts.slots.get(si).is_some_and(|slot| {
        commander_here(slot, facts.n)
            || slot.zone == zone::battlefield(facts.n)
                && slot.status & hidden == 0
                && crate::chars::flags_at(chars, si) & crate::chars::ch_flag::LOST_ALL == 0
                && !stub::defs(slot.card).is_empty()
    })
}

/// Whether a rebuild would write the bytes the index holds (07 "Data",
/// quiet refresh): built before, no shield row moved since
/// ([`derive::REPL_SEEN`]), and no slot with a dirty input or owed to the
/// view (another view took its bit, or `chars` flipped its abilities) was a
/// source at the last build (its per-object head is set) or is one now.
fn quiet(r: &Refresh<'_, '_, '_>, lay: Layout) -> bool {
    let dr = &r.parts.dr;
    if r.full || dr.view_generation(derive::REPL_SEEN) != derive::seen_sum(dr, SEEN_FACETS) {
        return false;
    }
    let (buf, ch, f) = (&*r.parts.repl_index, &*r.parts.chars, r.facts);
    !derive::any_owed(dr, SLOT_INPUTS, OWED, |si| {
        u16_at(buf, lay.by_object() + 2 * si) != NIL || lists(f, ch, si)
    })
}

/// The kinds a read of the index could show without a refresh (a superset;
/// 03 "No listener"), or `None` when only a refresh can tell: the index was
/// built, no shield row moved since, and no slot the dirty summary or the
/// owed set names is now a source (a commander outside the command zone, or
/// a battlefield card with a replacement definition; the `chars` tests only
/// remove sources, so they are skipped). The last build's kind mask then
/// holds every entry a refresh would write. Costs a walk over the dirty
/// summary, nothing on a fresh index, and pulls nothing.
pub fn may_hear<G, D>(g: &G, d: &mut D) -> Option<u128>
where
    G: derive::Source + ?Sized,
    D: derive::Buffer + ?Sized,
{
    let kinds = super::read(&*d).ok()?.kinds();
    if derive::fresh_by_mask(&*d, super::ID) {
        return Some(kinds);
    }
    let dr = d.parts().dr;
    if dr.view_generation(super::ID as usize) == 0
        || dr.view_generation(derive::REPL_SEEN) != derive::seen_sum(&dr, SEEN_FACETS)
    {
        return None;
    }
    let mut facts = None;
    let new = derive::owed_within(&dr, SLOT_INPUTS, OWED, |si| {
        let f = facts.get_or_insert_with(|| g.facts());
        let bf = zone::battlefield(f.n);
        f.slots.get(si).is_some_and(|s| {
            commander_here(s, f.n) || s.zone == bf && !stub::defs(s.card).is_empty()
        })
    });
    (new == Some(false)).then_some(kinds)
}
