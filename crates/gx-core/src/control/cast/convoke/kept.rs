//! `gx-core::control::cast::convoke::kept`: the second supply a convoke or
//! improvise payment may count (CR 601.2g, 601.2h, 702.51a, 702.126a; #6407).
//!
//! Mana abilities come before the tap that pays, so a permanent another
//! source's leg sacrifices or taps for mana is not there to tap afterwards:
//! `units_slow` leaves such a permanent's tap-pay unit out (`legs::kinds::taken`).
//! Which permanent a leg takes is the walk's choice, made before any spell is
//! known, and a payment may need the other: the leg takes a permanent already
//! tapped for its own mana, or its source makes its mana another way, and the
//! candidate taps to pay. This module builds that supply: every candidate whose
//! tap-pay unit adds to what it makes (no mana of its own counted, or mana
//! that neither taps nor gives it up) is kept out of every mana ability's
//! costs and `{T}` (`Bar::keeping`), and taps to pay. Each supply is a payment
//! the rules allow; one supply serves the listing and every stage of the cast
//! alike, so `units_slow` keeps the one [`better`] says, never both. Built only
//! when a leg took such a candidate.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#payment-order-6012h).

use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use gx_prog::casting::Casting;
use gx_prog::spell::GENERIC;

use super::super::super::{Ctx, GameStore, StepError, activate};
use super::super::SlotWalk;
use super::{allowed_pips, merge_slot_tap_pay, pull_tap_repl, tap_prohibited};
use crate::mana;

/// Swaps `supply` (with `gen_only`) for the kept one ([`supply`]) when that is
/// [`better`].
#[cold]
#[inline(never)]
pub(super) fn choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: Spot<'_, '_>,
    (taken, delve): (Option<&[u32; activate::SLOT_WORDS]>, u8),
    (have, gen_only): (&mut mana::Supply, &mut u8),
) -> Result<(), StepError> {
    let ((_, spell), (_, admit), _) = at;
    let Some(taken) = taken else {
        return Ok(());
    };
    if let Some(k) = supply(cx, at, (taken, delve))?
        && better(
            (cx.env.derive.prog, spell, admit),
            (&k.0, k.1),
            (have, *gen_only),
        )
    {
        (*have, *gen_only) = k;
    }
    Ok(())
}

/// The mana of `slot` that its tap-pay unit merges with (`merge_slot_tap_pay`):
/// none when that mana neither taps nor gives up the permanent, which comes
/// first and taps to pay after (CR 601.2g, 601.2h, 605.3a: `keeps_unit`).
pub(super) fn slot_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    admit: u128,
) -> Result<activate::SlotMana, StepError> {
    let sm = activate::slot_mana(cx, seat, slot, admit)?;
    if sm != activate::SlotMana::None && activate::keeps_unit(cx, slot)? {
        return Ok(activate::SlotMana::None);
    }
    Ok(sm)
}

/// The spell's casting records and `(card, face)`, the seat and admission
/// mask, and the caller's skipped slot and bar.
type Spot<'r, 'b> = (
    (&'r [Casting], (u16, u8)),
    (u8, u128),
    (Option<u16>, &'b activate::Bar),
);

/// Mixes of kept and taken candidates [`supply`] tries past keeping them all.
const MIXES: usize = 4;

/// The supply where `seat`'s candidates whose tap-pay unit adds to their mana
/// are kept for tapping (module doc), under the caller's `skip` and `bar`, and
/// its generic-only units (`delve` of them already counted); `None` when no
/// leg of the walk took one (`taken`), the first supply then counting them.
/// With several taken, each kept alone beside the others taken is tried too
/// (an outlet sacrifices one creature, another convokes a colour), and the
/// [`better`] one is kept.
fn supply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ((recs, spell), (seat, admit), (skip, bar)): Spot<'_, '_>,
    (taken, delve): (&[u32; activate::SLOT_WORDS], u8),
) -> Result<Option<(mana::Supply, u8)>, StepError> {
    // Engine point (CR 601.2g, 702.51a): only the walk's own choice of what
    // its legs take is counted.
    if gx_state::mutant::on("tap-pay-kept-supply-unchecked") {
        return Ok(None);
    }
    cx.pull(ViewId::Chars)?;
    let check_tap = pull_tap_repl(cx)?;
    let mut walk = SlotWalk::empty();
    {
        let (v, r) = (cx.d.view(), cx.g.regions());
        for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            if r.slots
                .get(usize::from(si))
                .is_some_and(|s| s.status & (status::TAPPED | status::PHASED_OUT) == 0)
                && chars::get(&v, usize::from(si)).is_some_and(|e| {
                    e.controller() == seat
                        && allowed_pips(recs, chars::types(&e), chars::colours(&e)) != 0
                })
            {
                walk.insert(si);
            }
        }
    }
    let (mut kept, mut met) = ([0u32; activate::SLOT_WORDS], [0u32; activate::SLOT_WORDS]);
    while let Some(slot) = walk.pop() {
        if (check_tap && tap_prohibited(cx, slot))
            || slot_mana(cx, (seat, slot), admit)? != activate::SlotMana::None
        {
            continue;
        }
        let (w, bit) = (usize::from(slot) / 32, 1u32 << (slot % 32));
        if let (Some(k), Some(m)) = (kept.get_mut(w), met.get_mut(w)) {
            *k |= bit;
            *m |= bit & taken.get(w).copied().unwrap_or(0);
        }
    }
    let n = activate::bits(&met).take(2).count();
    if n == 0 {
        return Ok(None);
    }
    let ctx = (recs, seat, skip, bar, delve);
    let mut best = build(cx, ctx, &kept)?;
    for slot in activate::bits(&met).take(if n > 1 { MIXES } else { 0 }) {
        let mut keep = kept;
        for (k, m) in keep.iter_mut().zip(&met) {
            *k &= !m;
        }
        if let Some(k) = keep.get_mut(usize::from(slot) / 32) {
            *k |= 1 << (slot % 32);
        }
        let s = build(cx, ctx, &keep)?;
        if better(
            (cx.env.derive.prog, spell, admit),
            (&s.0, s.1),
            (&best.0, best.1),
        ) {
            best = s;
        }
    }
    Ok(Some(best))
}

/// The supply where the candidates in `keep` are kept out of every mana
/// ability's costs and `{T}` and tap to pay, with its generic-only units.
fn build<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (recs, seat, skip, bar, delve): (&[Casting], u8, Option<u16>, &activate::Bar, u8),
    keep: &[u32; activate::SLOT_WORDS],
) -> Result<(mana::Supply, u8), StepError> {
    let mut s = mana::Supply::of([0; unit::CELLS]);
    bar.potential_keeping(cx, (seat, skip), keep, &mut s)?;
    let mut gen_only = delve;
    for slot in activate::bits(keep) {
        let v = cx.d.view();
        let Some(e) = chars::get(&v, usize::from(slot)) else {
            continue;
        };
        let allow = allowed_pips(recs, chars::types(&e), chars::colours(&e));
        if merge_slot_tap_pay(activate::SlotMana::None, allow, &mut s, &mut gen_only) {
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
    }
    Ok((s, gen_only))
}

/// Whether supply `a` (with its generic-only units) is kept over `b`: it
/// alone pays the spell's printed cost (`flex::pays_printed`); else, when both
/// or neither do, it pays more generic, or as much and `b` pays no more kinds
/// of pip than it. One supply serves the listing and every stage alike, so a
/// total only the other supply pays is refused (#6407, `Left:` in its PR).
fn better(
    (prog, spell, admit): (&dyn Program, (u16, u8), u128),
    a: (&mana::Supply, u8),
    b: (&mana::Supply, u8),
) -> bool {
    let printed =
        |(s, n): (&mana::Supply, u8)| super::super::flex::pays_printed(prog, spell, (s, n, admit));
    let (pa, pb) = (printed(a), printed(b));
    if pa != pb {
        return pa;
    }
    let ((na, ta), (nb, tb)) = (reach(a, admit), reach(b, admit));
    na > nb || (na == nb && !(ta & !tb == 0 && ta != tb))
}

/// The most generic `s` pays with its `only` generic-only units, and the
/// coloured and colourless pips it pays one of, a bit each (`mana::pays`).
fn reach((s, only): (&mana::Supply, u8), admit: u128) -> (u16, u8) {
    let with = |k: usize, n: u8| {
        let mut p = [0u8; 8];
        if let Some(x) = p.get_mut(k) {
            *x = n;
        }
        mana::pays(s, &p, admit)
    };
    let (mut lo, mut hi) = (0u8, u8::try_from(s.units()).unwrap_or(u8::MAX));
    while lo < hi {
        let mid = hi - (hi - lo) / 2;
        if with(GENERIC, mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let kinds = (0..6).filter(|&k| with(k, 1)).fold(0u8, |m, k| m | 1 << k);
    (u16::from(lo) + u16::from(only), kinds)
}
