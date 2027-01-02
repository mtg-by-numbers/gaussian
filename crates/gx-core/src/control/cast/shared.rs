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
//! The same holds for two targets that must share a type, or must share none
//! ([`atom::ALIKE`]), but what they have in common is read from the two as they are now: a
//! first target that is gone leaves the later one only as it is, and two that broke the rule
//! before may both stay (CR 115.7d). Two targets "controlled by different players" are such a pair
//! too ([`Filter::pair_rule`]). On resolution both are illegal once the two, both still
//! there, break the rule ([`recheck_resolve`], CR 608.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::{Atom, atom};
use gx_prog::spell::Target;
use gx_state::journal::{FullLog, Journal, MarkHandle, MarkOps, pool};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::ViewId;

use super::candidates::feasible::joint;
use super::candidates::{candidates, candidates_with, upto};
use super::{Ctx, GameStore, MARK, SLOT_BASE, StepError, controller, targets_of};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::exec::{SEAT_LIMIT, UNCHOSEN};
use crate::filter_cx::targets::{unlike, unlike_left};

/// The place whose controller or type target `t` compares its own with, if any.
fn first_of(t: &Target) -> Option<usize> {
    (t.filter.atoms.iter())
        .take(usize::from(t.filter.atoms_n))
        .find(|a| {
            a.kind == atom::ALIKE
                || a.kind == atom::CONTROLLER_TARGET_PLAYER && a.value & atom::OF_OBJECT != 0
        })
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
/// illegal: it is of another graveyard than the first now is, it breaks the word's rule of types
/// with a first that was changed, or one of them took it. `alike`: the filter of place `k` that
/// holds such a rule.
fn torn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, alike): (ObjRef, Option<Target>),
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
    if ts.get(lo..k).is_some_and(|w| w.contains(&v)) {
        return true;
    }
    match alike {
        // Engine point (CR 115.7d): the later target stays though it is unlike the new first.
        Some(spec) => {
            !gx_state::mutant::on("kept-target-unlike-new-first")
                && changed(cx, o, lo)
                && unlike(cx, &spec, ts, v)
        }
        None => stands(cx, first).is_some_and(|(w, _)| w != owner),
    }
}

/// The filter of place `k` of `o` when it compares its type with the word's first target.
fn alike_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    k: usize,
) -> Option<Target> {
    let spell = super::spell_of(cx.g, cx.env.derive.prog, o.slot)?;
    let t = spell.targets.get(k)?;
    t.pair_rule().map(|_| *t)
}

/// Whether target `k` of `o`, whose new targets the top frame chooses, was changed: the frame's
/// mark recorded another before it.
fn changed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    k: usize,
) -> bool {
    let Some(top) = cx.top() else {
        return false;
    };
    let h = MarkHandle(cx.read(top.at as usize + MARK, 4) as u32);
    let r = cx.g.regions();
    let run = (r.slots.get(usize::from(o.slot)))
        .and_then(|s| gx_state::event::emit::stack_word::run(s.targets_at));
    run.is_some_and(|(first, _)| {
        let old = r.mb.word_at_mark(h, pool::TARGETS, first + k);
        old.is_some_and(|w| r.targets.get(first + k).is_some_and(|t| t.to_u32() != w))
    })
}

/// CR 608.2b: two targets that must share a type, or none, are both illegal when both are there
/// and break the rule. The later one's own test says so of itself, so only one that is `dead` is
/// looked at; the first is marked here. A later one that left is compared as it last was.
/// Asked only where some target is dead and some is not.
#[cold]
#[inline(never)]
pub(crate) fn recheck_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    targets: &[u32; 8],
    (live_mask, dead, live): (&mut u8, &mut u8, &mut usize),
) -> Result<(), StepError> {
    // Engine point (CR 608.2b): the first target of such a pair stays legal.
    if gx_state::mutant::on("unlike-first-target-stays-legal") {
        return Ok(());
    }
    for (k, (spec, &v)) in specs.iter().zip(targets).enumerate() {
        let Some(lo) = spec.pair_rule().and_then(Atom::earlier) else {
            continue;
        };
        if *dead >> k & 1 == 0 || *live_mask >> lo & 1 == 0 {
            continue;
        }
        // A later target that names the first's controller is one restriction on the later
        // target alone (CR 608.2b; 74b08a70's ruling of 2010-03-01) unless both are places of
        // one "two target ..." word: the earlier target stays legal on its own. A word-place
        // marker (atom::WORD_PLACE) is that shared word.
        let one_word = (spec
            .filter
            .atoms
            .iter()
            .take(usize::from(spec.filter.atoms_n)))
        .any(|a| a.kind == atom::TARGET_REF && a.value & atom::WORD_PLACE != 0);
        if !one_word
            && spec.pair_rule().is_some_and(|a| {
                a.kind == atom::CONTROLLER_TARGET_PLAYER && a.cmp == gx_prog::filter::cmp::EQ
            })
        {
            continue;
        }
        cx.pull(ViewId::Chars)?;
        // Engine point (CR 608.2b): wrong, a second target that left takes the first with it.
        if unlike(cx, spec, targets, v)
            || unlike_left(cx, spec, targets, v)
            || gx_state::mutant::on("gone-target-takes-the-other")
        {
            *dead |= 1 << lo;
            *live_mask &= !(1 << lo);
            *live = live.saturating_sub(1);
        }
    }
    Ok(())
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
        let alike = alike_at(cx, o, i);
        torn(cx, (o, alike), &ts, (lo, i))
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
        return (i..hi).any(|k| {
            let alike = alike_at(cx, o, k);
            torn(cx, (o, alike), &ts, (lo, k))
        });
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
    if let Some(second) = specs.get(lo + 1).filter(|t| t.pair_rule().is_some()) {
        return pair(cx, (o, i), (specs, second, lo), &ts, each);
    }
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

/// [`list`] for two targets with a rule of types ([`atom::ALIKE`]): a first one is offered where
/// the later one can go with it, as it is or changed, or is gone; a later one, where it goes
/// with the first as it is now, and only as it is once the first is gone.
#[cold]
#[inline(never)]
fn pair<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, i): (ObjRef, usize),
    (specs, second, lo): (&[Target], &Target, usize),
    ts: &[u32; 8],
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    let by = controller(cx.g, o);
    let (Some(&first), Some(&later)) = (ts.get(lo), ts.get(lo + 1)) else {
        return Ok(());
    };
    let with = |first: u32| {
        let mut a = [UNCHOSEN; gx_prog::filter::MAX_TARGET_REFS];
        a.iter_mut().zip(ts).for_each(|(a, &t)| *a = t);
        if let Some(a) = a.get_mut(lo) {
            *a = first;
        }
        a
    };
    let there = |v: Option<(u8, bool)>| v.is_some_and(|(_, there)| there);
    // CR 115.3: one card is not both targets of the word.
    // Engine point (CR 115.3): wrong, the later place takes the card of the first too.
    let twice = gx_state::mutant::on("pair-takes-one-card-twice");
    let is = move |c: u32, first: u32| {
        !twice && c == SLOT_BASE + u32::from(ObjRef::from_u32(first).slot)
    };
    if i != lo {
        if there(stands(cx, first)) {
            let with = with(first);
            return candidates_with(cx, second, o.slot, (by, 0), Some(&with), |c| {
                is(c, first) || each(c)
            });
        }
        let held = SLOT_BASE + u32::from(ObjRef::from_u32(later).slot);
        let held = there(stands(cx, later)).then_some(held);
        return candidates(cx, second, o.slot, (by, 0), |c| Some(c) != held || each(c));
    }
    let Some(spec) = specs.get(lo) else {
        return Ok(());
    };
    let mut all = [0u32; SLOT_WORDS];
    candidates(cx, spec, o.slot, (by, 0), |c| {
        if let Some(s) = c.checked_sub(SLOT_BASE)
            && let Some(w) = all.get_mut(s as usize / 32)
        {
            *w |= 1 << (s % 32);
        }
        true
    })?;
    let stays = there(stands(cx, later));
    for s in bits(&all) {
        let Some(incarnation) = (cx.g.regions().slots.get(usize::from(s))).map(|x| x.incarnation)
        else {
            break;
        };
        let new = ObjRef {
            slot: s,
            incarnation,
        }
        .to_u32();
        let now = with(new);
        // Engine point (CR 115.7d): a first target that nothing goes with is offered.
        let mut goes = new == first
            || !stays
            || gx_state::mutant::on("new-first-target-goes-with-none")
            || later != new && !unlike(cx, second, &now, later);
        if !goes {
            candidates_with(cx, second, o.slot, (by, 0), Some(&now), |c| {
                goes = !is(c, new);
                !goes
            })?;
        }
        if goes && !each(SLOT_BASE + u32::from(s)) {
            return Ok(());
        }
    }
    Ok(())
}
