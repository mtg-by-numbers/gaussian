//! Rows that move with their cards (06 "Incremental behaviour"): a search
//! redeal gives a hidden library or hand slot another card, and the row the
//! root already holds for that card's old slot is the row a rebuild would
//! write, when nothing but the card's identity differs between the two slots.
//! [`pinned`] names the slots effects and indexes hold on to, [`row_moves`]
//! decides one pair, [`adopt_row`] writes the row and [`adopted`] tells the
//! dependent views. Nothing here allocates.
//!
//! The ground, clause by clause: a card in a hidden zone has only its printed
//! values (CR 400.2) and the layer walk reads them from the card, the zone and
//! the slot's non-identity fields (CR 613.1); a static that works there (CDA,
//! CR 604.3) or an effect that locked the object (CR 611.2c) reads other slots
//! or the slot itself, so those slots are pinned; a commander's marker moves
//! with its card (CR 903.9b), so the pair must agree on the rest.

use super::codec;
use crate::ce::{self, part::zone_bit};
use crate::derive::{self, Buffer, Facts, Parts, Source, View, ViewId};
use crate::{repl_index, trig_index};
use gx_state::event::emit::ce_scope;
use gx_state::event::facet::FacetSet;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// Slot-set words a pinned set needs: the largest layout's S/32.
pub const WORDS: usize = gx_state::store::n8::SET_WORDS;

/// The slot facets any built view reads: a slot whose dirty mask meets them has
/// a view that still owes it a refresh.
const BUILT_INPUTS: FacetSet = {
    let mut m = 0;
    let mut rest: &[derive::Spec] = &derive::SPECS;
    while let [s, tail @ ..] = rest {
        if s.built {
            m |= s.slot_inputs;
        }
        rest = tail;
    }
    m
};

fn pin(out: &mut [u32], slot: usize) {
    if let Some(w) = out.get_mut(slot / 32) {
        *w |= 1 << (slot % 32);
    }
}

/// Fills `out` with the slots a row must not move from or to (design 5 (c),
/// guards 3 to 5): every `ce` entry's source, every live record's source and locked
/// objects (CR 611.2c), and every slot an indexed trigger or replacement names.
/// Also every slot a built view owes a refresh (a dirty mask meeting the views'
/// slot inputs, or an owed-set bit) and every slot whose row has `granted` or
/// `spill` set. `g` is the root store; `d` is the root's `derived`, or a fork of
/// it not yet written (its bytes equal the root's). `d` is `&mut` for the
/// dirty and owed reads. False, and nothing may move, unless `chars` is fresh, `out` holds a bit per
/// slot, and both indexes read.
///
/// A slot whose `ce` entries all go with its card (`ce::relocate`) is not
/// pinned for them: it is set in `riders`, and who moves its row moves the
/// entries too.
pub fn pinned<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &mut D,
    out: &mut [u32],
    riders: &mut [u32],
) -> bool {
    let v = d.view();
    if d.fresh_mask() & ViewId::Chars.bit() as u32 == 0 || out.len() * 32 < v.s {
        return false;
    }
    let (Ok(trig), Ok(repl)) = (trig_index::read(d), repl_index::read(d)) else {
        return false;
    };
    let f = g.facts();
    let w = v.s / 32;
    out.get_mut(..w).unwrap_or(&mut []).fill(0);
    riders.fill(0);
    ce::relocate::sources(&v, |src, rides| {
        if let Some(s) = f.resolve(src) {
            pin(if rides { &mut *riders } else { &mut *out }, s);
        }
    });
    for (i, rec) in f.ce.iter().enumerate() {
        if f.ce_free
            .get(i / 32)
            .is_none_or(|m| m & (1 << (i % 32)) != 0)
        {
            continue;
        }
        pin_record(&f, rec.src, rec.scope, w, out);
    }
    // A slot at or past the high-water mark was never used: its row is zero
    // and no index names it, so the walk stops there.
    for s in 0..f.slot_high.min(v.s) {
        // A granted-ability chain or a spill head is an index into a pool of
        // this buffer: that row cannot move to another.
        // Read at their offsets: decoding the whole row per slot was most of
        // this walk's cost (SRCH-DRV3).
        let (spill, granted) = codec::grants_at(v.chars, s);
        let plain = granted == 0 && spill == 0;
        if !plain || trig.by_object(s) != trig_index::NIL || repl.by_object(s) != repl_index::NIL {
            pin(out, s);
        }
    }
    let s = v.s;
    // A slot some built view still owes a refresh: a dirty mask that meets
    // their inputs, or a bit in an owed set.
    let dr = d.parts().dr;
    for slot in 0..dr.high() {
        if dr.dirty_slot(slot) & BUILT_INPUTS != 0 {
            pin(out, slot);
        }
    }
    for which in 0..gx_state::event::emit::OWED_VIEWS {
        for k in 0..s.div_ceil(64) {
            let mut bits = dr.owed_word(which, k);
            while bits != 0 {
                pin(out, 64 * k + bits.trailing_zeros() as usize);
                bits &= bits - 1;
            }
        }
    }
    true
}

/// A live record's source and what its scope names: a locked set's members, or
/// the one locked object.
fn pin_record(f: &Facts<'_>, src: u32, scope: u32, w: usize, out: &mut [u32]) {
    if let Some(s) = f.resolve(src) {
        pin(out, s);
    }
    if let Some(set) = ce_scope::set(scope) {
        let words = f.locked.get(set * w..set * w + w).unwrap_or(&[]);
        for s in derive::members(words) {
            pin(out, s);
        }
    } else if scope != ce_scope::NONE
        && let Some(s) = f.resolve(scope)
    {
        pin(out, s);
    }
}

/// Whether two slots agree in every field `chars` reads besides the card's
/// identity (`card`, `face`, `base`, `cmdr`): owner, controller, `ctl_base`,
/// `status`, `attached`, `stack_source`, the three counter cells, `spill`,
/// `cast_x`, `cast_as` and `down` (`chars::base` and the counter passes).
#[inline]
fn same_frame(a: &Slot, b: &Slot) -> bool {
    // `owner` and `controller` are the two nibbles of one byte: one compare.
    a.bits_owner == b.bits_owner
        && a.ctl_base == b.ctl_base
        && a.status == b.status
        && a.attached == b.attached
        && a.stack_source == b.stack_source
        && (a.counters_0, a.counters_1, a.counters_2) == (b.counters_0, b.counters_1, b.counters_2)
        && a.spill == b.spill
        && a.cast_x == b.cast_x
        && a.cast_as == b.cast_as
        && a.down == b.down
}

/// Whether `dst`'s row may be replaced by `src`'s once `dst` holds `src`'s
/// card (CR 400.2, 613.1, 604.3, 611.2c, 903.9b): both slots are live, distinct
/// and in one library or one hand (clause 1), agree in everything but identity
/// ([`same_frame`], clause 2), and neither is in `pinned`. The guard's other
/// clauses are folded into [`pinned`]: a slot some view owes a refresh (3) and a
/// row with granted abilities or a spill head (5) are pinned there.
pub fn row_moves<G: Source + ?Sized>(g: &G, pinned: &[u32], src: usize, dst: usize) -> bool {
    row_moves_in(&g.facts(), pinned, src, dst)
}

/// [`row_moves`] over facts built once: a redeal tests hundreds of pairs, and
/// building [`Facts`] per pair cost more than the test (SRCH-DRV3).
pub fn row_moves_in(f: &Facts<'_>, pinned: &[u32], src: usize, dst: usize) -> bool {
    let (Some(a), Some(b)) = (f.slots.get(src), f.slots.get(dst)) else {
        return false;
    };
    if src == dst || a.zone == zone::NONE || a.zone != b.zone {
        return false;
    }
    if !matches!(
        ce::zone_bit_of(a.zone, f.n),
        zone_bit::LIBRARY | zone_bit::HAND
    ) || !same_frame(a, b)
    {
        return false;
    }
    let is_pinned = |s: usize| pinned.get(s / 32).is_none_or(|w| w & (1 << (s % 32)) != 0);
    !is_pinned(src) && !is_pinned(dst)
}

/// Fills `plain` and `hand`, for [`Pair::of`]: the slots in their owner's hand or
/// library that are not in `pinned` and agree with that owner's first such slot
/// in all [`same_frame`] reads (so any two of one owner agree), and which of
/// them are in the hand. Asked once for a root, where the pair tests would ask
/// each slot again in every world.
pub fn plain_slots<G: Source + ?Sized>(g: &G, pinned: &[u32], plain: &mut [u32], hand: &mut [u32]) {
    let f = g.facts();
    plain.fill(0);
    hand.fill(0);
    let mut first = [None::<&Slot>; 16];
    for (i, s) in f.slots.iter().enumerate().take(f.slot_high) {
        let owner = usize::from(s.owner());
        let held = s.zone == zone::hand(owner);
        if (!held && s.zone != zone::library(owner)) || derive::has(pinned, i) {
            continue;
        }
        let Some(of) = first.get_mut(owner) else {
            continue;
        };
        if same_frame(of.get_or_insert(s), s) {
            pin(plain, i);
            if held {
                pin(hand, i);
            }
        }
    }
}

/// [`row_moves_in`] for the pair (`src`, `dst`), from the bits of [`plain_slots`]
/// when both slots are plain, else by the test itself.
#[inline]
pub fn pair_moves(
    f: &Facts<'_>,
    (pinned, plain, hand): (&[u32], &[u32], &[u32]),
    src: usize,
    dst: usize,
) -> bool {
    if derive::has(plain, src) && derive::has(plain, dst) {
        return src != dst && derive::has(hand, src) == derive::has(hand, dst);
    }
    row_moves_in(f, pinned, src, dst)
}

/// Writes `root`'s row of `src` as `parts`' row of `dst`, keeping `dst`'s `gen`
/// as `commit` does: an equal row writes nothing; else `gen` goes up by one, a
/// wrap bumps the `chars` epoch, and `changed` names every field (a superset of
/// those that differ: it is bookkeeping an image of a row clears). It sets
/// neither `chars_moved` nor an owed set: the guard proved no dependent view
/// holds anything for either slot. Returns whether the row changed; call
/// [`adopted`] with the OR of them.
#[inline]
pub fn adopt_row(root: &View<'_>, parts: &mut Parts<'_>, src: usize, dst: usize) -> bool {
    if src >= root.s || dst >= parts.dr.s {
        return false;
    }
    // The rows as bytes (the codec is a bijection, so byte equality is entry
    // equality): an equal row is skipped before anything is decoded, and the
    // new row is the root's bytes with `dst`'s `gen` and `changed` patched in,
    // never re-encoded (SRCH-DRV3).
    let old = codec::bytes_at(parts.chars, dst);
    let mut new = codec::bytes_at(root.chars, src);
    codec::copy_history(&old, &mut new);
    if eq56(&old, &new) {
        return false;
    }
    let o_gen = u16::from_le_bytes([old[28], old[29]]);
    let (g, wrapped) = o_gen.overflowing_add(1);
    codec::set_history(&mut new, if wrapped { 0 } else { g }, u16::MAX);
    if wrapped {
        parts.dr.bump_view(derive::CHARS_EPOCH);
    }
    codec::put_bytes(parts.chars, dst, &new);
    true
}

/// Inline 7-word equality over 56-byte `ChEntry` encodings (avoids libc `bcmp`).
#[inline(always)]
fn eq56(a: &[u8; 56], b: &[u8; 56]) -> bool {
    let (ac, _) = a.as_chunks::<8>();
    let (bc, _) = b.as_chunks::<8>();
    let mut d = 0u64;
    for (&x, &y) in ac.iter().zip(bc) {
        d |= u64::from_le_bytes(x) ^ u64::from_le_bytes(y);
    }
    d == 0
}

/// After the rows of one redeal moved (`moved`: any [`adopt_row`] returned
/// true): the `chars` output generation goes up, and every already-fresh built
/// dependent (`trig_index`, `repl_index`, `sba_cand`) stays fresh with its view
/// generation advanced to match the bumped `CHARS_OUT` stamp.
///
/// Soundness: [`pinned`] and [`row_moves`] guarantee that no moved slot is
/// referenced by `trig_index`, `repl_index`, `ce` (unless relocated via
/// `ce::relocate`), or `sba_cand`, and every moved pair lies in one hidden hand
/// or library with identical non-identity frame fields, so those built views
/// remain byte-identical to a rebuild from `Derived::ZERO`. Unbuilt dependents
/// and dependents that were already stale leave the fresh mask as before.
pub fn adopted<D: Buffer + ?Sized>(d: &mut D, moved: bool) {
    if moved {
        let mut dr = d.parts().dr;
        let fresh = dr.fresh();
        let deps = derive::dependents(ViewId::Chars as usize);
        dr.bump_view(derive::CHARS_OUT);
        let mut keep = 0u32;
        for v in ViewId::ALL {
            let bit = u32::from(v.bit());
            if u32::from(deps) & bit != 0 && v.spec().built && fresh & bit != 0 {
                let s = derive::stamp(&dr, v.spec());
                derive::set_view_generation(&mut dr, v as usize, derive::sealed(s));
                keep |= bit;
            }
        }
        let drop = u32::from(deps) & !keep;
        if drop != 0 {
            dr.unfresh(drop);
        }
    }
}
