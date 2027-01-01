//! `gx-core::control::activate::walk`: the slots that may activate for a
//! seat, walked from `gx_view::act_sets` ([`each`], [`try_controlled`]): moved
//! out of `activate.rs` so that file keeps room under the line cap.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};
use gx_view::act_sets;
use gx_view::derive::{Buffer, View, ViewId};

use super::SLOT_WORDS;
use crate::control::{Ctx, GameStore, StepError};

/// Calls `f` with each slot that may activate for `seat`, ascending, until
/// it returns `Ok(false)` or errors: `seat`'s permanents with a non-mana
/// ability from `gx_view::act_sets`, or with `mana` its mana sources. A
/// permanent counts when its layer-2 controller from `chars` is `seat`
/// (D12, CR 613.1b, 602.2), it has not lost all abilities
/// (CR 613.1f; F9) and its face has a non-mana activated ability (a mana
/// ability, for `mana`; CR 602.1, 605.1a; only [`list`](super::list) walks
/// the non-mana set). `sba_cand`'s refresh keeps those sets, so an
/// enumeration costs the members, not the battlefield. It is not phased out
/// (CR 702.26b), which the store alone says. Propagates a view-pool capacity
/// stall (D5).
#[inline]
pub(crate) fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: bool,
    mut f: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, u16) -> Result<bool, StepError>,
) -> Result<(), StepError> {
    walk(cx, seat, mana, false, |cx, slot, _| f(cx, slot))
}

/// [`each`], and with `masked` each slot's `act_sets::to_decode` mask: a
/// slot with none is skipped. Propagates a `SbaCand` view-pool capacity stall
/// (D5).
#[inline]
pub(super) fn walk<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: bool,
    masked: bool,
    f: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, u16, u64) -> Result<bool, StepError>,
) -> Result<(), StepError> {
    cx.pull(ViewId::SbaCand)?;
    let words = act_sets::walked(&cx.d.view(), usize::from(seat), mana).mask();
    if words == 0 {
        return Ok(());
    }
    if masked {
        walk_words::<_, _, _, _, true>(cx, seat, mana, words, f)
    } else {
        walk_words::<_, _, _, _, false>(cx, seat, mana, words, f)
    }
}

#[inline(always)]
fn slot_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    mana: bool,
    c: u8,
) -> Option<u64> {
    if c != act_sets::OVERFLOW {
        return Some(u64::from(c));
    }
    match decode_overflow_slot(cx, slot, mana, true) {
        0 => None,
        mask => Some(mask),
    }
}

#[inline(never)]
fn walk_words<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MASKED: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: bool,
    mut words: u64,
    mut f: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, u16, u64) -> Result<bool, StepError>,
) -> Result<(), StepError> {
    let mut want = [0u8; 32];
    while words != 0 {
        let k = words.trailing_zeros() as usize;
        words &= words - 1;
        let mut live = live_word(cx, (seat, mana), k, MASKED.then_some(&mut want));
        while live != 0 {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let slot = (32 * k + b) as u16;
            let w = if !MASKED {
                0
            } else if let Some(mask) = slot_mask(cx, slot, mana, want.get(b).copied().unwrap_or(0))
            {
                mask
            } else {
                continue;
            };
            #[cfg(debug_assertions)]
            debug_assert!(
                crate::control::real::stands(cx),
                "a trial left slot {slot} its board"
            );
            if !f(cx, slot, w)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Word `k` of [`each`]'s set with the slots off the battlefield or phased
/// out removed; with `want`, less those with no mask (`want[b]`, [`walk`]).
#[inline(always)]
fn live_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, mana): (u8, bool),
    k: usize,
    mut want: Option<&mut [u8; 32]>,
) -> u32 {
    let v = cx.d.view();
    let mut m = act_sets::walked(&v, usize::from(seat), mana).word(k);
    if m == 0 {
        return 0;
    }
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let slots = r.slots;
    let base = 32 * k;
    let mut live = 0u32;
    while m != 0 {
        let b = m.trailing_zeros() as usize;
        m &= m - 1;
        let si = base + b;
        let (st, mut on) = live_slot(&v, slots.get(si), bf, (si, mana));
        if on && let Some(c) = want.as_deref_mut().and_then(|w| w.get_mut(b)) {
            let tapped = st & status::TAPPED != 0 && !super::pay::tapped_haste_point(&v, si);
            *c = act_sets::to_decode(&v, si, mana, tapped);
            on = *c != 0;
        }
        live |= u32::from(on) << b;
    }
    live
}

/// The status of the permanent in slot `si`, and whether its abilities, its mana
/// abilities with `mana`, may be activated: it is on the battlefield (zone `bf`), phased in, and not detained.
#[inline(always)]
fn live_slot(v: &View<'_>, s: Option<&Slot>, bf: u8, (si, mana): (usize, bool)) -> (u16, bool) {
    let st = s
        .filter(|s| s.zone == bf)
        .map_or(status::PHASED_OUT, |s| s.status);
    // CR 701.35a, 602.5: a detained permanent's abilities can't be activated, nor the mana abilities of one that a
    // rule keeps from them.
    let on = st & status::PHASED_OUT == 0 && !gx_view::chars::cant_activate(v, si, mana);
    (st, on)
}

/// [`walk`] with `masked`, reading each slot only as it comes: for a caller that
/// as a rule stops at the first few.
pub(super) fn walk_lazy<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: bool,
    mut f: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, u16, u64) -> Result<bool, StepError>,
) -> Result<(), StepError> {
    cx.pull(ViewId::SbaCand)?;
    let mut words = act_sets::walked(&cx.d.view(), usize::from(seat), mana).mask();
    while words != 0 {
        let k = words.trailing_zeros() as usize;
        words &= words - 1;
        let mut m = act_sets::walked(&cx.d.view(), usize::from(seat), mana).word(k);
        while m != 0 {
            let si = 32 * k + m.trailing_zeros() as usize;
            m &= m - 1;
            #[cfg(debug_assertions)]
            debug_assert!(
                crate::control::real::stands(cx),
                "a trial left slot {si} its board"
            );
            let want = want_of(cx, mana, si);
            if want != 0 && !f(cx, si as u16, want)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// The abilities of the permanent in slot `si`, a member of the walked set, that [`walk`] gives with
/// `masked`; none where it gives no such slot.
#[inline(always)]
fn want_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mana: bool,
    si: usize,
) -> u64 {
    let v = cx.d.view();
    let r = cx.g.regions();
    let (st, on) = live_slot(&v, r.slots.get(si), zone::battlefield(r.n), (si, mana));
    if !on {
        return 0;
    }
    let tapped = st & status::TAPPED != 0 && !super::pay::tapped_haste_point(&v, si);
    match act_sets::to_decode(&v, si, mana, tapped) {
        act_sets::OVERFLOW => decode_overflow_slot(cx, si as u16, mana, true),
        c => u64::from(c),
    }
}

/// The abilities of the permanent in `slot` that [`walk`] gives for `seat` with `masked`.
pub(super) fn wanted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: bool,
    slot: u16,
) -> Result<u64, StepError> {
    cx.pull(ViewId::SbaCand)?;
    let (k, b) = (usize::from(slot) / 32, slot % 32);
    let v = cx.d.view();
    let set = act_sets::walked(&v, usize::from(seat), mana);
    let on = k < SLOT_WORDS && set.mask() >> k & 1 != 0 && set.word(k) >> b & 1 != 0;
    Ok(if on {
        want_of(cx, mana, slot.into())
    } else {
        0
    })
}

/// Whether `seat` controls at least one live, activatable mana source on the
/// battlefield (assumes `SbaCand` is already fresh). Exits on the first live slot.
pub(super) fn any_live_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    let mut words = act_sets::walked(&cx.d.view(), usize::from(seat), true).mask();
    if words == 0 {
        return false;
    }
    let mut want = [0u8; 32];
    while words != 0 {
        let k = words.trailing_zeros() as usize;
        words &= words - 1;
        if live_word(cx, (seat, true), k, Some(&mut want)) != 0 {
            return true;
        }
    }
    false
}

/// Cold `u64` mask decode when an 8-bit inline mask equals [`act_sets::OVERFLOW`].
#[cold]
#[inline(never)]
pub(super) fn decode_overflow_slot<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    mana: bool,
    check_tapped: bool,
) -> u64 {
    let si = usize::from(slot);
    let v = cx.d.view();
    cx.g.regions().slots.get(si).map_or(0, |s| {
        act_sets::decode_maybe_overflow(
            &v,
            s,
            cx.env.derive.prog,
            si,
            mana,
            check_tapped && s.status & status::TAPPED != 0,
        )
    })
}

/// [`each`]'s slots as a bitset (the eight-seat layout has the most slots,
/// so every layout's slots fit). Propagates a `SbaCand` capacity stall (D5).
#[inline]
pub(crate) fn try_controlled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: bool,
) -> Result<[u32; SLOT_WORDS], StepError> {
    let mut set = [0u32; SLOT_WORDS];
    each(cx, seat, mana, |_, slot| {
        if let Some(w) = set.get_mut(usize::from(slot) / 32) {
            *w |= 1 << (slot % 32);
        }
        Ok(true)
    })?;
    Ok(set)
}

/// Non-fallible wrapper over [`try_controlled`] retained solely for
/// `cast::autopay::plan::collect_admit` (owned by lane `I1459d`); all other
/// callers use [`try_controlled`] and pull `SbaCand` before calling `plan`.
#[inline]
pub(crate) fn controlled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: bool,
) -> [u32; SLOT_WORDS] {
    try_controlled(cx, seat, mana).unwrap_or([0; SLOT_WORDS])
}

/// The mana abilities of the permanent in `slot` worth decoding: its mana
/// mask less the `{T}` ones when the store says it is tapped (CR 602.5a),
/// one status read before any decode. Every ability left out would fail
/// `ready` on `can_tap`. Propagates a `SbaCand` capacity stall (D5).
#[inline]
pub(crate) fn mana_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u64, StepError> {
    cx.pull(ViewId::SbaCand)?;
    let tapped =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| s.status & status::TAPPED != 0);
    Ok(mana_mask_of(cx, slot, tapped))
}

/// [`mana_mask`] with the `{T}` abilities whatever the store says: one that is under way may have tapped
/// its source for its own cost (CR 602.2b).
pub(crate) fn every_mana_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u64, StepError> {
    cx.pull(ViewId::SbaCand)?;
    Ok(mana_mask_of(cx, slot, false))
}

/// The mask of a permanent's mana abilities, less the `{T}` ones when it is `tapped`.
#[inline]
fn mana_mask_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    tapped: bool,
) -> u64 {
    match act_sets::to_decode(&cx.d.view(), usize::from(slot), true, tapped) {
        act_sets::OVERFLOW => decode_overflow_slot(cx, slot, true, tapped),
        c => u64::from(c),
    }
}

/// How many abilities of `seat`'s permanents cost mana, so that a listing could ask the payment judge
/// about them (CR 602.2b, 605.3a): one that costs none is not asked about, and one with `{T}` of a
/// tapped permanent is not ready (CR 602.5a).
pub(in crate::control) fn cost_mana<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<u32, StepError> {
    let symbol = |l: &Leg| l.kind == leg::FLEX_PIP;
    let costs = |ab: &Ability<'_>| ab.cost != [0; 8] || ab.costs.iter().any(symbol);
    let mut n = 0;
    for mana in [false, true] {
        walk(cx, seat, mana, true, |cx, slot, mut want| {
            while want != 0 {
                let i = want.trailing_zeros() as u8;
                want &= want - 1;
                let ab = super::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
                n += u32::from(ab.is_some_and(|ab| costs(&ab)));
            }
            Ok(true)
        })?;
    }
    Ok(n)
}

/// Whether `test` holds for a mana ability of `seat`, one that is off now too. Propagates a
/// `SbaCand` capacity stall (D5).
pub(in crate::control) fn any_mana_ability<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut test: impl FnMut(u16, &gx_prog::spell::Ability<'_>) -> bool,
) -> Result<bool, StepError> {
    let mut found = false;
    each(cx, seat, true, |cx, slot| {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 && !found {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let ab = super::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
            found = ab.is_some_and(|ab| ab.mana && test(slot, &ab));
        }
        Ok(!found)
    })?;
    Ok(found)
}
