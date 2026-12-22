//! `gx-core::control::activate::tap_cost::another`: a `{T}` mana ability whose cost
//! taps another permanent, in a payment window (CR 601.2g, 605.3a, 118.3, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "A tap
//! gives up the source's other abilities".
//!
//! Activating it spends two permanents or more: the source's `{T}` and the ones the
//! cost taps, which then make no mana and pay no other source's cost. The total stays
//! payable when, for some set of permanents that can pay the cost, the pool, what the
//! ability adds and the potential of the seat with that set tapped pay it. The seat
//! picks the set after it activates the ability, so one is enough. What is tapped can
//! still be sacrificed for mana (CR 701.21a: [`SkipSlots::tapped`]).
//!
//! [`judge`] calls an ability dead only when no set pays, whichever way each other
//! source chooses ([`pays_for_taps`]). Past its walks, or when a walk built its supply
//! short, it says neither, and the caller answers as for any `{T}` ability; where any walk
//! may be short ([`walks_short`]) it calls each live.

use gx_state::event::mana as unit;
use gx_view::act_sets;
use gx_view::derive::Buffer;

use super::super::potential::{chosen_ty, each, life_cost, merge_all, pays_for_taps};
use super::super::{Met, SkipSlots, bar::Lost, plain, try_potential_into_without_life, walk};
use super::*;
use crate::mana::{self, Supply};

/// Whether `ab` is a `{T}` ability that also taps another permanent and stays.
pub(in crate::control::activate) fn taps_another(ab: &Ability<'_>) -> bool {
    ab.tap && ab.costs.iter().any(|l| l.kind == leg::TAP_UNTAPPED) && !costs::removes_self(ab)
}

/// The permanents tapped as a walk begins, and the slot it skips.
#[derive(Clone, Copy)]
struct Tapped<'a>(Option<u16>, &'a [u32; SLOT_WORDS]);

impl SkipSlots for Tapped<'_> {
    fn skipped(&self, slot: u16) -> bool {
        self.0 == Some(slot)
    }
    fn tapped(&self, slot: u16) -> bool {
        // Engine point (CR 118.3, 701.21a): what a cost tapped is no longer there to give up.
        SkipSlots::skipped(self.1, slot)
            && !gx_state::mutant::on("pay-window-tapped-helper-is-gone")
    }
}

/// What one ability adds: constant cells, or units each of a type picked as it
/// resolves (`potential::each`).
#[derive(Clone, Copy)]
struct Made {
    bit: u64,
    each: Option<(u16, u8, u8)>,
    cells: [u32; unit::CELLS],
}

impl Made {
    /// Whether `s` with this mana pays `total`; true when `s` has no room for it.
    fn pays(&self, s: &Supply, total: &WidePips, admit: u128) -> bool {
        let mut s = *s;
        for &w in self.cells.iter().filter(|&&w| unit::count(w) != 0) {
            mana::merge(&mut s.cells, w);
        }
        if let Some((key, mask, n)) = self.each {
            let units = [(key, mask); 8];
            let room = (units.get(..usize::from(n))).is_some_and(|u| s.flex.push_buckets(u));
            if !room {
                return true;
            }
        }
        mana::pays(&s, total, admit)
    }
}

/// Abilities of one cost judged together, and the most walks for them where another
/// tap cost can choose otherwise.
const PEERS: usize = 8;
const WALKS: usize = 128;
/// The walks [`pays_for_taps`] can take for one set.
const OTHERWISE: usize = 17;

/// Of the abilities `mask` of the permanent in `slot` (its face `at`), each
/// [`taps_another`], those `total` stays payable after and those it does not.
pub(in crate::control::activate) fn judge<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, at, mut mask): (u16, Option<(u16, u8)>, u64),
    bar: &Bar,
    (total, admit): (&WidePips, u128),
) -> Result<(u64, u64), StepError> {
    let (prog, mut out) = (cx.env.derive.prog, (0u64, 0u64));
    while mask != 0 {
        let first = mask.trailing_zeros() as u8;
        mask &= mask - 1;
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, first) else {
            break;
        };
        // The abilities of one cost (one a colour) are judged by the same walks.
        let mut group = 1u64 << first;
        let mut left = mask;
        while left != 0 {
            let i = left.trailing_zeros() as u8;
            left &= left - 1;
            let peer = plain::ability_in(&*cx.d, prog, at, slot, i);
            group |= u64::from(peer.is_some_and(|(b, _)| b.costs == ab.costs)) << i;
        }
        mask &= !group;
        let Some(taps) = TapCost::of(cx, (seat, slot), &ab)? else {
            continue;
        };
        let how = (total, admit, life_cost(&ab));
        let (live, dead) = taps.judge(cx, seat, (slot, at, group), bar, how)?;
        out = (out.0 | live, out.1 | dead);
    }
    Ok(out)
}

impl TapCost {
    /// The permanents that can pay the leg and that `bar`'s frame does not need, those
    /// with no mana ability first; `None` past [`GUARD_MAX`] of them.
    fn helpers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &Ctx<'_, '_, J, L, G, C>,
        bar: &Bar,
    ) -> Option<([u16; GUARD_MAX], usize)> {
        let (mut held, mut k) = ([0u16; GUARD_MAX], 0usize);
        for mana in [false, true] {
            for c in bits(&self.cands).filter(|&c| !bar.holds_untapped(c)) {
                if act_sets::has_mana(&cx.d.view(), usize::from(c)) == mana {
                    *held.get_mut(k)? = c;
                    k += 1;
                }
            }
        }
        Some((held, k))
    }

    /// [`judge`] for the abilities `group`, which all have this leg.
    fn judge<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        (slot, at, group): (u16, Option<(u16, u8)>, u64),
        bar: &Bar,
        (total, admit, life): (&WidePips, u128, u32),
    ) -> Result<(u64, u64), StepError> {
        let n = self.n as usize;
        let Some((held, k)) = self.helpers(cx, bar) else {
            return Ok((0, 0));
        };
        // Nothing left to tap: the cost cannot be paid (CR 118.3).
        if k < n {
            return Ok((0, group));
        }
        // "Live", not neither: the caller's own test trusts the same walks.
        if walks_short(cx, seat, slot)? {
            return Ok((group, 0));
        }
        if n > TAP_SET_MAX || sets(k, n) > SETS_MAX || group.count_ones() as usize > PEERS {
            return Ok((0, 0));
        }
        let held = held.get(..k).unwrap_or(&[]);
        let (made, m) = made_by(cx, seat, (slot, at, group));
        let made = made.get(..m).unwrap_or(&[]);
        let (approx, mut open, mut dead) = (cx.env.mana_approx, group, 0u64);
        let strike = |open: &mut u64, s: &Supply| {
            for a in made {
                if *open & a.bit != 0 && a.pays(s, total, admit) {
                    *open &= !a.bit;
                }
            }
            *open == 0
        };
        let (mut turn, mut again) = (0usize, false);
        some_set(held, None, n, &mut |set| {
            // The first set pays for most: only when it does not, ask what no set can
            // pay for, the seat's mana with nothing tapped but the source.
            if turn == 1 {
                let mut s = Supply::of([0; unit::CELLS]);
                let mut met = Met::new();
                let none = [None; TAP_SET_MAX];
                supply(cx, seat, (slot, none, life), bar, (&mut s, &mut met))?;
                if met.alts().is_none() {
                    dead = open;
                    strike(&mut dead, &s);
                    open &= !dead;
                }
            }
            turn += 1;
            if open == 0 {
                return Ok(true);
            }
            let (mut s, mut met) = (Supply::of([0; unit::CELLS]), Met::new());
            supply(cx, seat, (slot, set, life), bar, (&mut s, &mut met))?;
            again |= met.alts().is_some();
            Ok::<_, StepError>(strike(&mut open, &s))
        })?;
        if open != 0 && again {
            // The walk pairs a tap cost with a helper before it knows the total.
            if turn * OTHERWISE > WALKS {
                return Ok((group & !open & !dead, 0));
            }
            some_set(held, None, n, &mut |set| {
                let (mut s, mut met) = (Supply::of([0; unit::CELLS]), Met::new());
                supply(cx, seat, (slot, set, life), bar, (&mut s, &mut met))?;
                let (tapped, lost) = after(slot, set, bar);
                let who = (
                    seat,
                    Tapped(bar.reserved(), &tapped),
                    Some(&lost),
                    bar.outer_reserved(),
                );
                pays_for_taps(cx, who, (life, 0), &met, &mut |s| strike(&mut open, s))
            })?;
        }
        let live = group & !open & !dead;
        if cx.env.mana_approx != approx {
            return Ok((live, 0));
        }
        Ok((live, open | dead))
    }
}

/// Whether a walk can count the mana of `seat` short once `slot` is tapped: another source
/// has a cost that taps two or more, which a walk lets take only permanents that make no
/// mana (`potential::legs::convert`; #6408). "It does not pay" is then no proof.
fn walks_short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    // Engine point (CR 601.2g, 605.3a): a short walk hides a colour that can pay.
    if gx_state::mutant::on("pay-window-missed-taps-unsaid") {
        return Ok(false);
    }
    let (prog, mut short) = (cx.env.derive.prog, false);
    walk(cx, seat, true, true, |cx, s, mut want| {
        let at = plain::face_of(cx.g, &*cx.d, prog, s);
        while want != 0 && s != slot {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            short |= plain::ability_in(&*cx.d, prog, at, s, i).is_some_and(|(ab, _)| {
                let two = ab
                    .costs
                    .iter()
                    .any(|l| l.kind == leg::TAP_UNTAPPED && l.n > 1);
                ab.mana && two
            });
        }
        Ok(!short)
    })?;
    Ok(short)
}

/// What the abilities `group` of `slot` add, one entry each.
fn made_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, at, mut group): (u16, Option<(u16, u8)>, u64),
) -> ([Made; PEERS], usize) {
    let none = Made {
        bit: 0,
        each: None,
        cells: [0; unit::CELLS],
    };
    let (mut out, mut m, prog) = ([none; PEERS], 0usize, cx.env.derive.prog);
    let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
    while group != 0 {
        let i = group.trailing_zeros() as u8;
        group &= group - 1;
        let (Some((ab, _)), Some(e)) =
            (plain::ability_in(&*cx.d, prog, at, slot, i), out.get_mut(m))
        else {
            break;
        };
        e.bit = 1u64 << i;
        match each::shape(&ab, src.1) {
            Some(x) => e.each = Some((x.key, x.mask, x.n)),
            None => merge_all(cx, &mut e.cells, &ab, seat, Some(slot), src),
        }
        m += 1;
    }
    (out, m)
}

/// The slots tapped once `slot`'s ability has tapped `set`, and `bar`'s [`Lost`] set
/// with them.
fn after(slot: u16, set: [Option<u16>; TAP_SET_MAX], bar: &Bar) -> ([u32; SLOT_WORDS], Lost) {
    let mut tapped = [0u32; SLOT_WORDS];
    let mut lost = bar.lost.unwrap_or([0; 2 * SLOT_WORDS]);
    // Engine point (CR 118.3, 118.10): what the cost taps can still pay another cost.
    let set = if gx_state::mutant::on("pay-window-helper-taps-twice") {
        [None; TAP_SET_MAX]
    } else {
        set
    };
    for c in set.into_iter().flatten().chain([slot]) {
        let (w, b) = (usize::from(c) / 32, 1u32 << (c % 32));
        if let Some(t) = tapped.get_mut(w) {
            *t |= b;
        }
        if let Some(t) = lost.get_mut(SLOT_WORDS + w) {
            *t |= b;
        }
    }
    (tapped, lost)
}

/// The seat's potential once `slot`'s ability has tapped `set` and paid `life`.
fn supply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, set, life): (u16, [Option<u16>; TAP_SET_MAX], u32),
    bar: &Bar,
    (s, met): (&mut Supply, &mut Met),
) -> Result<(), StepError> {
    let (tapped, lost) = after(slot, set, bar);
    let how = (
        Tapped(bar.reserved(), &tapped),
        Some(&lost),
        bar.outer_reserved(),
    );
    try_potential_into_without_life(cx, seat, how, (life, 0), (s, Some(met), None))
}
