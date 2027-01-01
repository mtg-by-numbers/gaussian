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
//! when a leg took such a candidate. A leg may also take a candidate the walk
//! left (a land taps the creature whose colour no pip needs, and the one the
//! walk took convokes, #6473), so each candidate no leg took is also left out
//! of the kept set in turn. The supplies are compared on the total asked about
//! first ([`Want`]: a listing's total, or the cast frame's, CR 601.2f), and
//! every taken or left-out candidate is tried, one per kind ([`first_of`]).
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

use super::super::super::{Ctx, FrameRef, GameStore, StepError, activate};
use super::super::{SlotWalk, stage};
use super::{allowed_pips, grant, merge_slot_tap_pay, pull_tap_repl, tap_prohibited};
use crate::cost::WidePips;
use crate::mana;

/// The total a supply is chosen against (CR 601.2f, 601.2g; #6473).
#[derive(Clone, Copy)]
pub(super) enum Want {
    /// None known: the printed cost decides.
    Printed,
    /// A listing's total.
    Total(WidePips),
    /// The cast frame's: its locked plan from stage `TOTAL` on, else the
    /// total that stage would lock with the choices made so far.
    Frame(FrameRef),
}

impl Want {
    /// The total, worked out only when two supplies are compared.
    fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<Option<WidePips>, StepError> {
        // Engine point (CR 601.2f, 601.2g): the printed cost alone chooses.
        if gx_state::mutant::on("tap-pay-supply-by-printed-cost") {
            return Ok(None);
        }
        let f = match self {
            Self::Printed => return Ok(None),
            Self::Total(t) => return Ok(Some(t)),
            Self::Frame(f) => f,
        };
        if matches!(f.pc, stage::MANA | stage::PAY | stage::COSTS) {
            return Ok(Some(cx.read_plan(f.at as usize)));
        }
        let o = super::super::obj(cx, f);
        let Some(spell) = super::super::spell_for(cx, cx.env.derive.prog, f, o.slot) else {
            return Ok(None);
        };
        super::super::total::locked(cx, f, o, &spell, &[0; 8])
    }
}

/// Swaps `supply` (with `gen_only`) for the kept one ([`supply`]) when that is
/// [`better`] for the total `want`.
#[cold]
#[inline(never)]
pub(super) fn choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, want): (Spot<'_, '_>, Want),
    (taken, delve): (Option<&[u32; activate::SLOT_WORDS]>, u8),
    (have, gen_only): (&mut mana::Supply, &mut u8),
) -> Result<(), StepError> {
    let ((_, spell), (_, admit), _) = at;
    let Some(taken) = taken else {
        return Ok(());
    };
    if let Some((k, total)) = supply(cx, at, (taken, delve), want)? {
        let to = (cx.env.derive.prog, spell, admit, total.as_ref());
        if better(to, (&k.0, k.1), (have, *gen_only)) {
            (*have, *gen_only) = k;
        }
    }
    Ok(())
}

/// The mana of `slot` that its tap-pay unit merges with (`merge_slot_tap_pay`):
/// none when that mana neither taps nor gives up the permanent, which comes
/// first and taps to pay after (CR 601.2g, 601.2h, 605.3a: `keeps_unit`), or when
/// each needs `gone`, the source being given up, for its cost (`needs_source`; #6952).
pub(super) fn slot_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, gone): (u8, u16, Option<u16>),
    admit: u128,
) -> Result<activate::SlotMana, StepError> {
    let sm = activate::slot_mana(cx, seat, slot, admit)?;
    if sm == activate::SlotMana::None || activate::keeps_unit(cx, slot)? {
        return Ok(activate::SlotMana::None);
    }
    // Engine point (CR 601.2g, 702.51a): the source left out counts as still there.
    let gone = gone.filter(|_| !gx_state::mutant::on("tap-pay-mana-by-source-left-out"));
    match gone {
        Some(gone) if activate::needs_source(cx, seat, slot, gone)? => Ok(activate::SlotMana::None),
        _ => Ok(sm),
    }
}

/// The spell's casting records and `(card, face)`, the seat and admission
/// mask, and the caller's skipped slot, source given up and bar.
type Spot<'r, 'b> = (
    (&'r [Casting], (u16, u8)),
    (u8, u128),
    (Option<u16>, Option<u16>, &'b activate::Bar),
);

/// A candidate's kind: its signature (types, colours and the pips it may pay
/// with them), name, power and toughness. Copies and tokens of one card are one
/// kind, and a leg's filter by type, subtype, colour or power takes either, so
/// each makes the same mix (state past those, such as counters, is not read).
type Kind = (u128, u32, i16, i16);

/// Kinds one mix loop remembers; past them each candidate is tried.
const KINDS: usize = 16;

/// The kinds one mix loop has tried, how many, and the candidates it saw.
type Tried = ([Kind; KINDS], usize, u16);

/// Whether the candidate in `slot` is tried: the first of its kind ([`Kind`])
/// in one mix loop ([`supply`], [`left_out`]; CR 601.2g, 702.51a). The
/// candidates tried are bounded by the kinds on the battlefield, not by a
/// count: a board of tokens of one kind costs one walk.
fn first_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    (kinds, n, seen): &mut Tried,
) -> bool {
    *seen = seen.saturating_add(1);
    // Engine point (CR 601.2g, 702.51a): only the first four candidates are
    // tried, so a fifth that a payment needs stays out of every mix.
    if gx_state::mutant::on("tap-pay-mixes-capped") {
        return *seen <= 4;
    }
    let v = cx.d.view();
    let (Some(e), Some(sig)) = (
        chars::get(&v, usize::from(slot)),
        chars::sig_at(&v, usize::from(slot)),
    ) else {
        return true;
    };
    let kind = (sig, e.name, e.power, e.toughness);
    if kinds.get(..*n).is_some_and(|k| k.contains(&kind)) {
        return false;
    }
    if let Some(k) = kinds.get_mut(*n) {
        (*k, *n) = (kind, *n + 1);
    }
    true
}

/// The supply where `seat`'s candidates whose tap-pay unit adds to their mana
/// are kept for tapping (module doc), under the caller's `skip` and `bar`, and
/// its generic-only units (`delve` of them already counted); `None` when no
/// leg of the walk took one (`taken`), the first supply then counting them.
/// With several taken, each kept alone beside the others taken is tried too
/// (an outlet sacrifices one creature, another convokes a colour), and so is
/// each candidate no leg took left out ([`left_out`]), one per kind it
/// is of ([`first_of`]); the [`better`] one for the total `want` is kept, and
/// returned with that total.
fn supply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ((recs, spell), (seat, admit), (skip, gone, bar)): Spot<'_, '_>,
    (taken, delve): (&[u32; activate::SLOT_WORDS], u8),
    want: Want,
) -> Result<Option<(Units, Option<WidePips>)>, StepError> {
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
            || slot_mana(cx, (seat, slot, gone), admit)? != activate::SlotMana::None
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
    let total = want.total(cx)?;
    let ctx = (recs, seat, skip, bar, delve);
    let mut best = build(cx, ctx, &kept)?;
    let at = (ctx, spell, admit, total.as_ref());
    let mut tried = ([(0, 0, 0, 0); KINDS], 0, 0);
    for slot in activate::bits(&met).filter(|_| n > 1) {
        if !first_of(cx, slot, &mut tried) {
            continue;
        }
        let mut keep = kept;
        for (k, m) in keep.iter_mut().zip(&met) {
            *k &= !m;
        }
        if let Some(k) = keep.get_mut(usize::from(slot) / 32) {
            *k |= 1 << (slot % 32);
        }
        consider(cx, at, &keep, &mut best)?;
    }
    left_out(cx, at, (&kept, &met), &mut best)?;
    Ok(Some((best, total)))
}

/// A supply and its generic-only units.
type Units = (mana::Supply, u8);

/// The caller's records, seat, skipped slot, bar and delve count ([`build`]).
type Build<'r, 'b> = (&'r [Casting], u8, Option<u16>, &'b activate::Bar, u8);

/// [`Build`] with the spell, its admission mask and the total asked about.
type At<'r, 'b, 't> = (Build<'r, 'b>, (u16, u8), u128, Option<&'t WidePips>);

/// Builds the supply keeping `keep` ([`build`]) and puts it in `best` when it
/// is [`better`] for the spell under `admit`.
fn consider<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (ctx, spell, admit, total): At<'_, '_, '_>,
    keep: &[u32; activate::SLOT_WORDS],
    best: &mut (mana::Supply, u8),
) -> Result<(), StepError> {
    let s = build(cx, ctx, keep)?;
    if better(
        (cx.env.derive.prog, spell, admit, total),
        (&s.0, s.1),
        (&best.0, best.1),
    ) {
        *best = s;
    }
    Ok(())
}

/// Leaves each candidate of `kept` that no leg took (not in `met`) out of the
/// kept set in turn, one per kind ([`first_of`]), for a leg to
/// take instead of the walk's choice ([`consider`]; CR 601.2g, 702.51a;
/// #6473): a land taps the creature whose colour no pip needs, and the one the
/// walk took taps to pay.
fn left_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: At<'_, '_, '_>,
    (kept, met): (&[u32; activate::SLOT_WORDS], &[u32; activate::SLOT_WORDS]),
    best: &mut (mana::Supply, u8),
) -> Result<(), StepError> {
    // Engine point (CR 601.2g, 702.51a): a leg takes only the candidate the
    // walk chose for it.
    if gx_state::mutant::on("tap-pay-leg-keeps-walk-victim") {
        return Ok(());
    }
    let mut free = *kept;
    for (f, m) in free.iter_mut().zip(met) {
        *f &= !m;
    }
    let mut tried = ([(0, 0, 0, 0); KINDS], 0, 0);
    for slot in activate::bits(&free) {
        if !first_of(cx, slot, &mut tried) {
            continue;
        }
        let mut keep = *kept;
        if let Some(k) = keep.get_mut(usize::from(slot) / 32) {
            *k &= !(1 << (slot % 32));
        }
        consider(cx, at, &keep, best)?;
    }
    Ok(())
}

/// The supply where the candidates in `keep` are kept out of every mana
/// ability's costs and `{T}` and tap to pay, with its generic-only units.
fn build<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (recs, seat, skip, bar, delve): Build<'_, '_>,
    keep: &[u32; activate::SLOT_WORDS],
) -> Result<(mana::Supply, u8), StepError> {
    let mut s = mana::Supply::of([0; unit::CELLS]);
    bar.potential_keeping(cx, (seat, skip), keep, &mut s)?;
    let (mut gen_only, mut idle) = (delve, 0u8);
    for slot in activate::bits(keep) {
        let v = cx.d.view();
        let Some(e) = chars::get(&v, usize::from(slot)) else {
            continue;
        };
        if grant::limited(recs, chars::types(&e)) {
            idle = idle.saturating_add(1);
            continue;
        }
        let allow = allowed_pips(recs, chars::types(&e), chars::colours(&e));
        if merge_slot_tap_pay(activate::SlotMana::None, allow, &mut s, &mut gen_only) {
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
    }
    Ok((s, gen_only.saturating_add(idle.min(grant::room(recs)))))
}

/// Whether supply `a` (with its generic-only units) is kept over `b`: it
/// alone pays `total`, the total asked about (CR 601.2f; [`Want`]); else, when
/// both or neither do, it alone pays the spell's printed cost
/// (`flex::pays_printed`); else it pays more generic, or as much and `b` pays
/// no more kinds of pip than it.
fn better(
    (prog, spell, admit, total): (&dyn Program, (u16, u8), u128, Option<&WidePips>),
    a: (&mana::Supply, u8),
    b: (&mana::Supply, u8),
) -> bool {
    if let Some(t) = total {
        let pays =
            |(s, n): (&mana::Supply, u8)| mana::pays(s, &mana::any::helped(t, n, admit), admit);
        let (pa, pb) = (pays(a), pays(b));
        if pa != pb {
            return pa;
        }
    }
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
