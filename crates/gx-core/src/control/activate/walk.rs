//! `gx-core::control::activate::walk`: the slots that may activate for a
//! seat, walked from `gx_view::act_sets` ([`each`], [`try_controlled`]): moved
//! out of `activate.rs` so that file keeps room under the line cap.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::act_sets;
use gx_view::derive::{Buffer, ViewId};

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
    walk_words(cx, seat, mana, masked, words, f)
}

#[inline(never)]
fn walk_words<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: bool,
    masked: bool,
    mut words: u64,
    mut f: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, u16, u64) -> Result<bool, StepError>,
) -> Result<(), StepError> {
    let mut want = [0u8; 32];
    while words != 0 {
        let k = words.trailing_zeros() as usize;
        words &= words - 1;
        let (mut live, overflow) = live_word(cx, (seat, mana), k, masked.then_some(&mut want));
        if overflow != 0 {
            if !walk_word_overflow(cx, mana, k, live, overflow, &want, &mut f)? {
                return Ok(());
            }
            continue;
        }
        while live != 0 {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let w = u64::from(want.get(b).copied().unwrap_or(0));
            if !f(cx, (32 * k + b) as u16, w)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Word `k` of [`each`]'s set with the slots off the battlefield or phased
/// out removed; with `want`, less those with no mask (`want[b]`, [`walk`]),
/// and a second bitmask of slots that overflowed inline 8-ability storage.
fn live_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, mana): (u8, bool),
    k: usize,
    mut want: Option<&mut [u8; 32]>,
) -> (u32, u32) {
    let v = cx.d.view();
    let mut m = act_sets::walked(&v, usize::from(seat), mana).word(k);
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let mut live = 0u32;
    let mut overflow = 0u32;
    while m != 0 {
        let b = m.trailing_zeros() as usize;
        m &= m - 1;
        let si = 32 * k + b;
        let st = r
            .slots
            .get(si)
            .filter(|s| s.zone == bf)
            .map_or(status::PHASED_OUT, |s| s.status);
        let mut on = st & status::PHASED_OUT == 0;
        if let (true, Some(c)) = (on, want.as_deref_mut().and_then(|w| w.get_mut(b))) {
            let m3 = act_sets::masks(&v, si);
            if act_sets::is_overflow(m3) {
                overflow |= 1u32 << b;
            } else {
                let [nonmana, mana_m, tap] = m3;
                *c = (if mana { mana_m } else { nonmana })
                    & if st & status::TAPPED != 0 { !tap } else { 0xFF };
                on = *c != 0;
            }
        }
        live |= u32::from(on) << b;
    }
    (live, overflow)
}

#[cold]
#[inline(never)]
fn walk_word_overflow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mana: bool,
    k: usize,
    mut live: u32,
    overflow: u32,
    small: &[u8; 32],
    f: &mut impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, u16, u64) -> Result<bool, StepError>,
) -> Result<bool, StepError> {
    let mut wide = [0u64; 32];
    {
        let v = cx.d.view();
        let prog = cx.env.derive.prog;
        let slots = cx.g.regions().slots;
        let mut bits = live;
        while bits != 0 {
            let b = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let w = if overflow & (1u32 << b) != 0 {
                let si = 32 * k + b;
                slots.get(si).map_or(0, |s| {
                    act_sets::to_decode_overflow(
                        &v,
                        s,
                        prog,
                        si,
                        mana,
                        s.status & status::TAPPED != 0,
                    )
                })
            } else {
                u64::from(small.get(b).copied().unwrap_or(0))
            };
            if w == 0 {
                live &= !(1u32 << b);
            } else if let Some(dst) = wide.get_mut(b) {
                *dst = w;
            }
        }
    }
    while live != 0 {
        let b = live.trailing_zeros() as usize;
        live &= live - 1;
        if !f(cx, (32 * k + b) as u16, wide.get(b).copied().unwrap_or(0))? {
            return Ok(false);
        }
    }
    Ok(true)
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
    let si = usize::from(slot);
    let Some(s) = cx.g.regions().slots.get(si) else {
        return Ok(0);
    };
    Ok(act_sets::to_decode_full(
        &cx.d.view(),
        s,
        cx.env.derive.prog,
        si,
        true,
        s.status & status::TAPPED != 0,
    ))
}
