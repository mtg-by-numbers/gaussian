//! `gx-core::control::cast::shared`: new targets for a word whose targets come "from a single
//! graveyard" (CR 115.7d, 707.10c, 601.2c).
//!
//! The first target of such a word says whose graveyard it is, and each later place compares
//! with it (`ControllerOf Target`; a card in a graveyard is its owner's, CR 108.4a). New targets
//! may never make a target that stays illegal, and their number stays what it was. So a first
//! card is offered only where its owner's graveyard has a card for every later place whose card
//! still stands, and a place the change made illegal has to change: neither its old card nor
//! `DONE` is an answer. A card that is gone was illegal before and may stay as it is.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::{Atom, atom};
use gx_prog::spell::Target;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::candidates::feasible::joint;
use super::candidates::{candidates, upto};
use super::{Ctx, GameStore, SLOT_BASE, StepError, controller, targets_of};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::exec::{SEAT_LIMIT, UNCHOSEN};

/// The place whose controller target `t` compares its own with, if any.
fn first_of(t: &Target) -> Option<usize> {
    (t.filter.atoms.iter())
        .take(usize::from(t.filter.atoms_n))
        .find(|a| a.kind == atom::CONTROLLER_TARGET_PLAYER && a.value & atom::OF_OBJECT != 0)
        .and_then(Atom::earlier)
        .map(usize::from)
}

/// The places `lo..hi` of the word of place `i`, two or more, when each later one shares its
/// controller with the first. `mask`: the word marks of [`upto`]; a word in the filter form
/// marks its places itself ([`joint::excluded`]).
pub(super) fn word(specs: &[Target], mask: u16, i: usize) -> Option<(usize, usize)> {
    let n = specs.len().min(8);
    let of = |k: usize, lo: usize| {
        (specs.get(k).filter(|_| k < n)).is_some_and(|t| {
            first_of(t) == Some(lo)
                && (upto::continues(mask, k) || joint::excluded(t, true) >> lo & 1 != 0)
        })
    };
    let lo = specs.get(i).and_then(first_of).unwrap_or(i);
    let mut hi = lo + 1;
    while of(hi, lo) {
        hi += 1;
    }
    (hi - lo >= 2 && (lo..hi).contains(&i)).then_some((lo, hi))
}

/// The owner of the card stored target `v` names, wherever it is now, and whether it still
/// stands where it was chosen (CR 400.7: one that moved is a new object).
fn stands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    v: u32,
) -> Option<(u8, bool)> {
    if v == UNCHOSEN || v < SEAT_LIMIT {
        return None;
    }
    let r = ObjRef::from_u32(v);
    let s = cx.g.regions().slots.get(usize::from(r.slot))?;
    Some((s.owner(), s.incarnation == r.incarnation))
}

/// Whether the new targets chosen before place `k` of the word from `lo` made the card it holds
/// illegal: it is of another graveyard than the first now is, or one of them took it.
fn torn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ts: &[u32],
    (lo, k): (usize, usize),
) -> bool {
    let (Some(&first), Some(&v)) = (ts.get(lo), ts.get(k)) else {
        return false;
    };
    // Engine point (CR 115.7d): a place keeps its card though the first is of another graveyard.
    if k <= lo || gx_state::mutant::on("kept-target-of-another-graveyard") {
        return false;
    }
    let Some((owner, true)) = stands(cx, v) else {
        return false;
    };
    stands(cx, first).is_some_and(|(w, _)| w != owner)
        || ts.get(lo..k).is_some_and(|w| w.contains(&v))
}

/// The word of place `i` of the stack object `o` ([`word`]).
fn word_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    i: usize,
) -> Option<(usize, usize)> {
    let prog = cx.env.derive.prog;
    let spell = super::spell_of(cx.g, prog, o.slot)?;
    word(spell.targets, upto::mask_of(cx, o.slot), i)
}

/// Whether place `i` of `o`, which chooses new targets, has to change ([`torn`]).
pub(super) fn has_to_change<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    i: usize,
) -> bool {
    word_at(cx, o, i).is_some_and(|(lo, _)| {
        let ts = targets_of(cx.g, o, i + 1);
        torn(cx, &ts, (lo, i))
    })
}

/// Whether a place from `i` to the end of its word in `o` has to change: it is torn ([`torn`]),
/// or an earlier place of any word took its target (CR 115.3).
pub(super) fn rest_torn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    i: usize,
) -> bool {
    if let Some((lo, hi)) = word_at(cx, o, i) {
        let ts = targets_of(cx.g, o, hi);
        return (i..hi).any(|k| torn(cx, &ts, (lo, k)));
    }
    // Engine point (CR 115.3): `DONE` leaves two places of one word on one object.
    if gx_state::mutant::on("copy-done-keeps-a-repeat") {
        return false;
    }
    let mask = upto::mask_of(cx, o.slot);
    let mut lo = i;
    while lo > 0 && upto::continues(mask, lo) {
        lo -= 1;
    }
    let ts = targets_of(cx.g, o, 8);
    let hi = upto::word_end(mask, i, 8);
    (i..hi).any(|k| {
        ts.get(k)
            .is_some_and(|v| *v != UNCHOSEN && ts.get(lo..k).is_some_and(|w| w.contains(v)))
    })
}

/// Offers `each` the cards place `i` of `o` may become, ascending: legal ones no earlier place
/// of the word `lo..hi` holds, of the first target's owner (at the first place: of any owner)
/// whose graveyard also has one for every later place whose card still stands.
#[cold]
#[inline(never)]
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, i): (ObjRef, usize),
    (specs, (lo, hi)): (&[Target], (usize, usize)),
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    let ts = targets_of(cx.g, o, hi);
    let mut later = 0;
    for &v in ts.get(i + 1..hi).unwrap_or(&[]) {
        later += usize::from(stands(cx, v).is_some_and(|(_, there)| there));
    }
    // Engine point (CR 115.7d): a graveyard too small for the later places is offered.
    if gx_state::mutant::on("new-first-target-strands-later") {
        later = 0;
    }
    let Some(spec) = specs.get(lo) else {
        return Ok(());
    };
    let by = controller(cx.g, o);
    let mut all = [0u32; SLOT_WORDS];
    candidates(cx, spec, o.slot, (by, 0), |c| {
        if let Some(s) = c.checked_sub(SLOT_BASE)
            && let Some(w) = all.get_mut(s as usize / 32)
        {
            *w |= 1 << (s % 32);
        }
        true
    })?;
    for &v in ts.get(lo..i).unwrap_or(&[]) {
        let slot = usize::from(ObjRef::from_u32(v).slot);
        if stands(cx, v).is_some_and(|(_, there)| there)
            && let Some(w) = all.get_mut(slot / 32)
        {
            *w &= !(1 << (slot % 32));
        }
    }
    let first = ts.get(lo).and_then(|&v| stands(cx, v)).map(|(w, _)| w);
    let slots = cx.g.regions().slots;
    let owner = |s: u16| slots.get(usize::from(s)).map(|x| x.owner());
    for s in bits(&all) {
        let w = owner(s);
        if (i == lo || w == first)
            && bits(&all).filter(|&x| owner(x) == w).count() > later
            && !each(SLOT_BASE + u32::from(s))
        {
            return Ok(());
        }
    }
    Ok(())
}
