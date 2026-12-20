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
/// took out.
pub(super) fn strike<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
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
        if act_sets::has_mana(&cx.d.view(), usize::from(c)) && own_only(cx, seat, c, lost, pools)? {
            clear_bit(cands, c);
            set_bit(&mut pools.trade[1], c);
            n += 1;
        }
    }
    Ok(n)
}

/// Whether every mana ability of `c` is cost-free, takes `c` away (CR 118.3)
/// and nothing other sources share, and one of them is ready: a `{T}` one only
/// while no leg tapped `c`.
fn own_only<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    c: u16,
    lost: Option<&Lost>,
    pools: &Pools,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let at = plain::face_of(cx.g, &*cx.d, prog, c);
    let (mut want, mut ready) = (mana_mask(cx, c)?, false);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, c, i) else {
            return Ok(false);
        };
        // One that takes what other sources share (a hand card, an object,
        // life) is counted apart and has no one shape to trade (`legs::emit_pools`).
        if !costs::removes_self(&ab) || !free(&ab) || super::shares(&ab) {
            return Ok(false);
        }
        ready = ready
            || (!lost_ab(lost, c, &ab)
                && (!ab.tap || (!bit(&pools.tapped, c) && pay::can_tap(cx, c)))
                && try_ready(cx, seat, c, &ab, true)?);
    }
    Ok(ready)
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
    let Some(p) = budget.pools else {
        return Ok(());
    };
    let mut done = [0u32; SLOT_WORDS];
    for t in bits(&p.trade[0]) {
        let Some(y) = outlet_yield(cx, seat, lost, budget, t)? else {
            continue;
        };
        let who = (seat, t, false, budget.outer_reserved, None);
        let [own, left] = split(cx, (who, &y.leg), (&p, &done), (budget.skip, lost));
        for c in bits(&own) {
            if trade_one(cx, seat, c, &y, s)? {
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
        if free && bit(&p.own_sac, c) && !bit(&p.tapped, c) {
            set_bit(&mut out[0], c);
        } else if free && bit(&p.trade[1], c) && !bit(&p.sac, c) {
            set_bit(&mut out[1], c);
        }
        true
    });
    out
}

/// Trades `c`'s own units for one more activation of the outlet `y`; whether it did.
fn trade_one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    c: u16,
    y: &Yield,
    s: &mut Supply,
) -> Result<bool, StepError> {
    let Some((u, n)) = convert::single(cx, seat, c)? else {
        return Ok(false);
    };
    let ok = match y.one {
        Some(o) => convert::put(s, ((u, n), o), (None, None), &mut cx.env.mana_approx),
        None => Some(s.coupled.push_pair([y.word, 0], 0, convert::words(u, n))),
    };
    Ok(ok == Some(true))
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
            if let Some(one) = convert::only_unit(&made) {
                let word = convert::word(one);
                return Ok(Some(Yield {
                    leg,
                    word,
                    one: Some(one),
                }));
            }
            let mut cells = made.cells.iter().filter(|&&w| unit::count(w) > 0);
            let lone = (made.flex.len == 0 && made.multi.len == 0 && made.coupled.len == 0)
                .then(|| cells.next().filter(|_| cells.next().is_none()))
                .flatten();
            return Ok(lone.map(|&word| Yield {
                leg,
                word,
                one: None,
            }));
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
