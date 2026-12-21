//! `gx-core::control::activate::potential::legs::trade`: a sacrifice outlet and
//! a source whose own mana ability sacrifices it (CR 118.3, 601.2g, 605.3a,
//! 701.21a).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! An outlet ([`outlet`]) is a cost-free mana ability without `{T}` whose one
//! cost is to sacrifice another permanent; it may be activated again for each
//! permanent it can take. A permanent is sacrificed once (CR 118.3), so one
//! whose own ready mana ability sacrifices it makes that mana or feeds the
//! outlet, never both. The walk reads sources in slot order, before the spell
//! is known: whichever it read first used to win, the permanent's own mana or
//! the outlet's, and a cost only the other pays was not listed (#6514). So the
//! outlet leaves such a permanent to its own ability ([`strike`]), and once the
//! walk is done each one its own ability counted is traded: its own units, or
//! one more activation of the outlet (`convert::put`).
//!
//! A permanent a tap leg tapped can still be sacrificed (CR 701.21a): the
//! outlet takes it as any other candidate, and a self-sacrificing one whose
//! `{T}` the tap leg spent is not left to its own ability.
//!
//! A permanent whose own ability also takes what other sources share (a hand
//! card, another object, life; #6528) is not left: its claim could starve a
//! source the walk reads later. Read first, its own ability without `{T}`
//! marks it ([`own`]) and it is traded as above. Taken by the outlet, it is
//! traded back once the walk is done ([`give`]), only when what the walk left
//! still pays its own costs: its own mana, or the outlet's units for it and
//! for each object the outlet took that its ability then takes.

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::derive::{Buffer, ViewId};

use super::super::slot::{self, lost_ab};
use super::super::{Ctx, GameStore, StepError, free, mana_mask};
use super::convert::{self, Unit};
use super::{Budget, Pools, Skip, bit, clear_bit, set_bit, take_same};
use crate::control::activate::bar::{self, Lost};
use crate::control::activate::{SLOT_WORDS, bits, costs, pay, plain, try_ready};
use crate::mana::{Supply, merge};

/// Whether `ab`, whose one pool leg is `l`, is an outlet: a mana ability
/// without `{T}`, mana cost or other cost leg, that sacrifices one other
/// permanent.
fn outlet(ab: &Ability<'_>, l: &Leg) -> bool {
    !ab.tap
        && ab.cost == [0; 8]
        && ab.costs.len() == 1
        && l.n == 1
        && matches!(l.kind, leg::SACRIFICE | leg::SACRIFICE_OTHER)
        && !costs::removes_self(ab)
        // Engine point (CR 118.3, 601.2g): the walk's first read of a
        // self-sacrificing source decides whether it makes its own mana or
        // feeds the outlet.
        && !gx_state::mutant::on("sac-outlet-spends-self-sac-source")
}

/// Takes out of `cands`, the candidates of `slot`'s leg `l` of `ab` when that is
/// an outlet's ([`outlet`]) in a walk that keeps what it takes and settles
/// (`flags`), the permanents whose own ready mana ability sacrifices them
/// ([`own_only`]), and marks `slot` and them for [`run`]; returns how many it
/// took out. When `cap` takes all the rest, they are marked as taken ([`give`]).
pub(super) fn strike<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, cap): (u8, u16, u16),
    (ab, l, flags): (&Ability<'_>, &Leg, [bool; 2]),
    (lost, cands): (Option<&Lost>, &mut [u32; SLOT_WORDS]),
    pools: &mut Pools,
) -> Result<u16, StepError> {
    if flags != [true; 2] || !outlet(ab, l) {
        return Ok(0);
    }
    set_bit(&mut pools.trade[0], slot);
    let (all, mut n) = (*cands, 0u16);
    for c in bits(&all) {
        if act_sets::has_mana(&cx.d.view(), usize::from(c))
            && own_only(cx, seat, c, lost, pools)? == Some([false, true])
        {
            clear_bit(cands, c);
            set_bit(&mut pools.trade[1], c);
            n += 1;
        }
    }
    if usize::from(cap) >= bits(cands).count() {
        for (t, c) in pools.trade[3].iter_mut().zip(cands.iter()) {
            *t |= c;
        }
    }
    Ok(n)
}

/// Marks `slot` sacrificed by its own mana ability without `{T}` (CR 118.3),
/// to trade ([`split`]).
pub(super) fn own(p: &mut Pools, slot: u16) {
    set_bit(&mut p.sac, slot);
    set_bit(&mut p.trade[2], slot);
}

/// Whether every mana ability of `c` is cost-free and takes `c` away (CR
/// 118.3); if so, `[shares, ready]`: whether one also takes what other sources
/// share (`super::shares`), and whether one is ready: a `{T}` one only while
/// no leg tapped `c`.
fn own_only<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    c: u16,
    lost: Option<&Lost>,
    pools: &Pools,
) -> Result<Option<[bool; 2]>, StepError> {
    let prog = cx.env.derive.prog;
    let at = plain::face_of(cx.g, &*cx.d, prog, c);
    let (mut want, mut shares, mut ready) = (mana_mask(cx, c)?, false, false);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, c, i) else {
            return Ok(None);
        };
        if !costs::removes_self(&ab) || !free(&ab) {
            return Ok(None);
        }
        shares |= super::shares(&ab);
        ready = ready
            || (!lost_ab(lost, c, &ab)
                && (!ab.tap || (!bit(&pools.tapped, c) && pay::can_tap(cx, c)))
                && try_ready(cx, seat, c, &ab, true)?);
    }
    Ok(Some([shares, ready]))
}

/// Trades each permanent an outlet [`strike`] marked could take, and whose own
/// ability the walk counted, for one more activation of that outlet: its
/// units, or the outlet's (`convert::put`). A permanent is traded once; one a
/// tap leg's pairing took is traded there ([`bonus`]). One the outlet left
/// whose own ability the walk did not count after all, the outlet takes.
#[cold]
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<(), StepError> {
    let Some(mut p) = budget.pools else {
        return Ok(());
    };
    let mut done = [0u32; SLOT_WORDS];
    // Engine point (CR 118.3, 601.2g): a self-sacrificing source with a shared
    // cost is not traded, so the walk's first read of it decides again.
    let shared = !(gx_state::mutant::LIVE && gx_state::mutant::on("self-sac-shared-cost-untraded"));
    if !shared {
        p.trade[2] = [0; SLOT_WORDS];
    }
    for t in bits(&p.trade[0]) {
        let Some(y) = outlet_yield(cx, seat, lost, budget, t)? else {
            continue;
        };
        let who = (seat, t, false, budget.outer_reserved, None);
        let [own, left] = split(cx, (who, &y.leg), (&p, &done), (budget.skip, lost));
        for c in bits(&own) {
            if trade_one(cx, (seat, c, lost), (&y, bit(&p.trade[2], c)), budget, s)? {
                set_bit(&mut done, c);
            }
        }
        for c in bits(&left) {
            match y.one {
                Some(o) => convert::put_back(s, o),
                None => merge(&mut s.cells, y.word),
            }
            set_bit(&mut done, c);
            set_bit(&mut budget.pools.get_or_insert(Pools::EMPTY).sac, c);
        }
        // The outlets' takes are known apart only for one outlet.
        if shared && bits(&p.trade[0]).nth(1).is_none() {
            give(cx, seat, (lost, &y), budget, (s, &mut done))?;
        }
    }
    swap(cx, seat, lost, budget, (&p, s))
}

/// Two outlets of different yields, no leg's fodder: each permanent the first
/// took (`strike`) that the second may take is a pair, the second's units for
/// the first's (CR 601.2g, 605.3a, 118.3: sacrificed once, to either). Only
/// the first such pair of outlets.
#[cold]
fn swap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    (p, s): (&Pools, &mut Supply),
) -> Result<(), StepError> {
    let mut outs = bits(&p.trade[0]);
    let Some(a) = outs
        .next()
        .filter(|&a| !bit(&p.sac, a) && bits(&p.trade[0]).nth(1).is_some())
    else {
        return Ok(());
    };
    // Engine point (CR 601.2g, 605.3a): the outlet the walk read first keeps
    // every permanent it took.
    let (Some(ya), false) = (
        outlet_yield(cx, seat, lost, budget, a)?,
        gx_state::mutant::on("outlet-swap-never-paired"),
    ) else {
        return Ok(());
    };
    // A forfeit is a cell word or one flexible unit (`Coupled::push_pair`).
    if ya.word >> 24 != 0 && unit::count(ya.word) != 1 {
        return Ok(());
    }
    for b in outs.filter(|&b| !bit(&p.sac, b)) {
        let Some(yb) = outlet_yield(cx, seat, lost, budget, b)?.filter(|y| y.word != ya.word)
        else {
            continue;
        };
        let mut took = [0u32; SLOT_WORDS];
        let (wa, skip) = ((seat, a, false, budget.outer_reserved, None), budget.skip);
        costs::each_unordered(cx, &ya.leg, wa, |c| {
            let free = !skip.is_some_and(|k| k.skipped(c))
                && !lost.is_some_and(|x| bar::lost_bit(x, 0, c) || bar::lost_bit(x, 1, c));
            // What `a` passed went to a later leg (`order`), not to it.
            let mine = c != a && c != b && p.pass != Some((c, a));
            if mine && free && bit(&p.trade[3], c) && bit(&p.sac, c) {
                set_bit(&mut took, c);
            }
            true
        });
        let (mut n, wb) = (0usize, (seat, b, false, budget.outer_reserved, None));
        costs::each_unordered(cx, &yb.leg, wb, |c| {
            n += usize::from(bit(&took, c));
            true
        });
        // As many pairs as fit (`COUPLED`).
        let _ = (0..n).all(|_| s.coupled.push_pair([yb.word, 0], 0, ya.word));
        break;
    }
    Ok(())
}

/// The candidates of outlet `who.1`'s leg `l` that `done` and `skip` leave and
/// `lost` does not bar: those whose own ability the walk counted, untapped, to
/// trade; and those the outlet left that nothing sacrificed, to take.
fn split<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (who, l): (costs::Who, &Leg),
    (p, done): (&Pools, &[u32; SLOT_WORDS]),
    (skip, lost): (Skip<'_>, Option<&Lost>),
) -> [[u32; SLOT_WORDS]; 2] {
    let mut out = [[0u32; SLOT_WORDS]; 2];
    costs::each_unordered(cx, l, who, |c| {
        let free = c != who.1
            && !bit(done, c)
            && !skip.is_some_and(|k| k.skipped(c))
            && !lost.is_some_and(|x| bar::lost_bit(x, 0, c) || bar::lost_bit(x, 1, c));
        if free && (bit(&p.own_sac, c) || bit(&p.trade[2], c)) && !bit(&p.tapped, c) {
            set_bit(&mut out[0], c);
        } else if free && bit(&p.trade[1], c) && !bit(&p.sac, c) {
            set_bit(&mut out[1], c);
        }
        true
    });
    out
}

/// Trades `c`'s own units for one more activation of the outlet `y`; whether
/// it did. Those of an ability without `{T}` that `own` marked (`pooled`) are
/// read by walking `c` again with its claims not taken.
fn trade_one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, c, lost): (u8, u16, Option<&Lost>),
    (y, pooled): (&Yield, bool),
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<bool, StepError> {
    let own = if pooled {
        let (pools, life) = (budget.pools, budget.life);
        let mut made = Supply::of([0; unit::CELLS]);
        let want = mana_mask(cx, c)?;
        budget.converting = true;
        let r = slot::source_with_want(cx, seat, c, want, lost, budget, &mut made);
        (budget.converting, budget.pools, budget.life) = (false, pools, life);
        r?;
        cx.pull(ViewId::Chars)?;
        cx.pull(ViewId::SbaCand)?;
        match (convert::only_unit(&made), made_words(&made)) {
            (Some(u), _) => Some((u, 1)),
            (None, Some([w, 0])) if w >> 24 == 0 => u8::try_from(unit::count(w))
                .ok()
                .map(|n| ((unit::key_of(w), 0), n)),
            _ => None,
        }
    } else {
        convert::single(cx, seat, c)?
    };
    let Some((u, n)) = own else {
        return Ok(false);
    };
    let ok = match y.one {
        Some(o) => convert::put(s, ((u, n), o), (None, None), &mut cx.env.mana_approx),
        None => Some(s.coupled.push_pair([y.word, 0], 0, convert::words(u, n))),
    };
    Ok(ok == Some(true))
}

/// Trades back each source the outlet `y` took (`strike`) whose own mana
/// abilities all sacrifice it and one takes a shared cost, when what the walk
/// left still pays that ability: its mana, or the outlet's units for it and
/// for each object the outlet took that the ability takes instead (CR 118.3,
/// 601.2g, 605.3a). The ability is walked again with the outlet's takes not
/// yet traded given back; what it claims stays claimed only when it trades.
#[cold]
fn give<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (lost, y): (Option<&Lost>, &Yield),
    budget: &mut Budget<'_>,
    (s, done): (&mut Supply, &mut [u32; SLOT_WORDS]),
) -> Result<(), StepError> {
    let Some(p0) = budget.pools else {
        return Ok(());
    };
    for c in bits(&p0.trade[3]) {
        let (Some(before), life) = (budget.pools, budget.life) else {
            return Ok(());
        };
        if bit(done, c)
            || bit(&before.own_sac, c)
            || bit(&before.trade[2], c)
            || budget.skip.is_some_and(|k| k.skipped(c))
            || lost.is_some_and(|x| bar::lost_bit(x, 0, c) || bar::lost_bit(x, 1, c))
            || own_only(cx, seat, c, lost, &before)?.is_none_or(|[sh, _]| !sh)
        {
            continue;
        }
        let mut back = p0.trade[3];
        for (b, d) in back.iter_mut().zip(done.iter()) {
            *b &= !d;
        }
        let p = budget.pools.get_or_insert(Pools::EMPTY);
        for (w, b) in p.sac.iter_mut().zip(&back) {
            *w &= !b;
        }
        let mut made = Supply::of([0; unit::CELLS]);
        let want = mana_mask(cx, c)?;
        slot::source_with_want(cx, seat, c, want, lost, budget, &mut made)?;
        cx.pull(ViewId::Chars)?;
        cx.pull(ViewId::SbaCand)?;
        let p = budget.pools.get_or_insert(Pools::EMPTY);
        let mut gone = p.sac;
        for (g, b) in gone.iter_mut().zip(&back) {
            *g &= b;
        }
        clear_bit(&mut gone, c);
        for (w, b) in p.sac.iter_mut().zip(&before.sac) {
            *w |= b;
        }
        (p.own_sac, p.trade[2]) = (before.own_sac, before.trade[2]);
        let k = bits(&gone).count();
        let ws = made_words(&made).zip(forfeit(y.word, k));
        if ws.is_some_and(|(ws, h)| s.coupled.push_pair(ws, 0, h)) {
            set_bit(done, c);
            for (d, g) in done.iter_mut().zip(&gone) {
                *d |= g;
            }
        } else {
            (budget.pools, budget.life) = (Some(before), life);
        }
    }
    Ok(())
}

/// The outlet's units for one activation of word `w` and `k` more: `w` itself,
/// or for `k > 0` one cell word of them all; `None` for a flexible `w` then.
fn forfeit(w: u32, k: usize) -> Option<u32> {
    if k == 0 {
        return Some(w);
    }
    let n = usize::from(unit::count(w)).checked_mul(k + 1)?;
    (w >> 24 == 0)
        .then(|| u8::try_from(n).ok())
        .flatten()
        .map(|n| unit::word(unit::key_of(w), n))
}

/// The words `made` holds: one unit, fixed or flexible, or one or two cell
/// words; `None` for another shape.
fn made_words(made: &Supply) -> Option<[u32; 2]> {
    if let Some(one) = convert::only_unit(made) {
        return Some([convert::word(one), 0]);
    }
    if made.flex.len != 0 || made.multi.len != 0 || made.coupled.len != 0 {
        return None;
    }
    let mut cells = made.cells.iter().copied().filter(|&w| unit::count(w) > 0);
    let out = [cells.next()?, cells.next().unwrap_or(0)];
    cells.next().is_none().then_some(out)
}

/// The word one activation of an outlet adds for `c`, a permanent whose own
/// ability the walk counted and a tap leg's pairing taps (`convert::pair`):
/// tapped, it can still be sacrificed (CR 701.21a), so that side of the pair
/// also has the outlet's mana. `None` when no outlet takes `c`.
#[cold]
pub(super) fn bonus<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    c: u16,
) -> Result<Option<u32>, StepError> {
    let Some(p) = budget
        .pools
        .filter(|p| bit(&p.own_sac, c) && p.trade[0] != [0; SLOT_WORDS])
    else {
        return Ok(None);
    };
    if lost.is_some_and(|x| bar::lost_bit(x, 0, c) || bar::lost_bit(x, 1, c)) {
        return Ok(None);
    }
    for t in bits(&p.trade[0]) {
        let Some(y) = outlet_yield(cx, seat, lost, budget, t)? else {
            continue;
        };
        let (who, mut hit): (costs::Who, _) =
            ((seat, t, false, budget.outer_reserved, None), false);
        costs::each_unordered(cx, &y.leg, who, |k| {
            hit = k == c && c != t;
            !hit
        });
        if hit {
            return Ok(Some(y.word));
        }
    }
    Ok(None)
}

/// One activation of an outlet: its leg, the mana word it adds, and that word
/// as a unit when it is one.
struct Yield {
    leg: Leg,
    word: u32,
    one: Option<Unit>,
}

/// [`Yield`] of `t`'s first outlet ability; `None` for none, or for a yield of
/// more than one word.
fn outlet_yield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    t: u16,
) -> Result<Option<Yield>, StepError> {
    let prog = cx.env.derive.prog;
    let at = plain::face_of(cx.g, &*cx.d, prog, t);
    let mut want = mana_mask(cx, t)?;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        if let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, t, i)
            && let Some(&leg) = ab.costs.first().filter(|l| outlet(&ab, l))
        {
            // Its peers of the same costs (one per colour of "any colour") are
            // one choice, as the walk counts them (`legs::emit_pools`).
            let mask = (1u64 << i) | take_same(&*cx.d, prog, (t, at), ab.costs, &mut want);
            let mut made = Supply::of([0; unit::CELLS]);
            budget.converting = true;
            let r = slot::source_with_want(cx, seat, t, mask, lost, budget, &mut made);
            budget.converting = false;
            r?;
            cx.pull(ViewId::Chars)?;
            cx.pull(ViewId::SbaCand)?;
            let one = convert::only_unit(&made);
            return Ok(made_words(&made)
                .filter(|w| w[1] == 0)
                .map(|[word, _]| Yield { leg, word, one }));
        }
    }
    Ok(None)
}

/// Takes out of `cands` the permanents whose own mana ability sacrifices or, coupled,
/// taps them (`coupled::spare_kind`): those of a coupled ability, then those of a
/// cost-free one, to sacrifice only when no other candidate is left (CR 118.3:
/// a permanent is sacrificed once, so the leg spares the one whose own ability
/// still makes mana; a coupled one it takes is traded for the leg's mana).
#[cold]
pub(super) fn spared<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cands: &mut [u32; SLOT_WORDS],
) -> Result<[[u32; SLOT_WORDS]; 2], StepError> {
    let mut out = [[0u32; SLOT_WORDS]; 2];
    if gx_state::mutant::on("sac-leg-takes-coupled-source") {
        return Ok(out);
    }
    let all = *cands;
    for c in bits(&all) {
        if !act_sets::has_mana(&cx.d.view(), usize::from(c)) {
            continue;
        }
        if let Some(set) = super::super::coupled::spare_kind(cx, c)?.and_then(|k| out.get_mut(k)) {
            clear_bit(cands, c);
            set_bit(set, c);
        }
    }
    Ok(out)
}
