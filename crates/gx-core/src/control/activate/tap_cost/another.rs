//! `gx-core::control::activate::tap_cost::another`: a mana ability whose cost taps
//! other permanents, in a payment window (CR 601.2g, 605.3a, 118.3, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "A tap
//! gives up the source's other abilities".
//!
//! Activating it spends the permanents the cost taps, and the source when the cost has
//! `{T}`: they make no mana then and pay no other source's cost. With no `{T}` the source
//! may be one of those, and it can be activated again. The total stays
//! payable when, for some set of permanents that can pay the cost, the pool, what the
//! ability adds and the potential of the seat with that set tapped pay it. The seat
//! picks the set after it activates the ability, so one is enough. What is tapped can
//! still be sacrificed for mana (CR 701.21a: [`SkipSlots::tapped`]).
//!
//! [`judge`] calls an ability dead only when no set pays, whichever way each other
//! source chooses ([`pays_for_taps`]). Past its walks, or when a walk built its supply
//! short, it says neither ([`unsure`]). The walk lets few tap costs take
//! a permanent that makes mana itself, so dead also asks that the total stays unpaid with
//! every use of a tap cost the untapped permanents still allow ([`More`]).

use gx_prog::spell::Pips;
use gx_state::event::mana as unit;
use gx_state::mutant::limit::{self, Limit};
use gx_view::act_sets;
use gx_view::derive::Buffer;

use super::super::potential::{
    chosen_ty, coupled, each, life_cost, manatrig, merge_all, pays_for_taps,
};
use super::super::{Met, SkipSlots, bar::Lost, plain, try_potential_into_without_life, walk};
use super::more::More;
use super::*;
use crate::judge::Yield;
use crate::mana::{self, Supply};

/// Whether the cost of `ab` taps other permanents than by its own `{T}` and `ab` stays.
pub(in crate::control::activate) fn taps_another(ab: &Ability<'_>) -> bool {
    // Engine point (CR 601.2g, 605.3a): a cost with no `{T}` is not tested.
    (ab.tap || !gx_state::mutant::on("pay-window-only-tap-sources"))
        && ab.costs.iter().any(|l| l.kind == leg::TAP_UNTAPPED)
        && !costs::removes_self(ab)
}

/// The permanents tapped as a walk begins, and the slots it skips.
#[derive(Clone, Copy)]
pub(super) struct Tapped<'a>(
    pub(super) [Option<u16>; 2],
    pub(super) &'a [u32; SLOT_WORDS],
);

impl SkipSlots for Tapped<'_> {
    fn skipped(&self, slot: u16) -> bool {
        self.0.skipped(slot)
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
pub(super) struct Made {
    pub(super) bit: u64,
    each: Option<(u16, u8, u8)>,
    cells: [u32; unit::CELLS],
    /// Its mana cost and the classes of the units that may pay it, when they are asked
    /// for: what it adds pays no part of that cost (CR 601.2g).
    cost: Option<(Pips, u128)>,
}

impl Made {
    const NONE: Self = Self {
        bit: 0,
        each: None,
        cells: [0; unit::CELLS],
        cost: None,
    };

    /// The units it adds: constant cells, and those of a type picked as it resolves.
    pub(super) fn parts(&self) -> (&[u32; unit::CELLS], Yield) {
        let (key, mask, n) = self.each.unwrap_or_default();
        let picked = Yield {
            key,
            mask,
            n,
            ..Yield::default()
        };
        (&self.cells, picked)
    }

    /// Whether `s` with this mana pays `total`; true when `s` has no room for it.
    pub(super) fn pays(&self, s: &Supply, total: &WidePips, admit: u128) -> bool {
        if let Some((cost, own)) = &self.cost {
            let picked = |(key, mask, n)| mana::coupled::flex_word(key, mask, n);
            let word = (self.each).map_or(0, |e| picked(e) | mana::coupled::INDEPENDENT);
            let a = (cost, &self.cells, [word, 0]);
            return mana::coupled::pays_after_words(s, a, total, (admit, *own));
        }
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

/// Takes from `open` the abilities `s` pays for; true when none is left.
pub(super) fn strike(
    made: &[Made],
    open: &mut u64,
    s: &Supply,
    (total, admit): (&WidePips, u128),
) -> bool {
    for a in made {
        if *open & a.bit != 0 && a.pays(s, total, admit) {
            *open &= !a.bit;
        }
    }
    *open == 0
}

/// Abilities of one cost judged together, and the most walks for them where another
/// tap cost can choose otherwise.
pub(super) const PEERS: usize = 8;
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
            let same = |b: &Ability<'_>| b.costs == ab.costs && b.tap == ab.tap;
            group |= u64::from(peer.is_some_and(|(b, _)| same(&b))) << i;
        }
        mask &= !group;
        let Some(taps) = TapCost::of(cx, (seat, slot), &ab)? else {
            continue;
        };
        let how = (total, admit, life_cost(&ab), ab.tap);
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
        (total, admit, life, own): (&WidePips, u128, u32, bool),
    ) -> Result<(u64, u64), StepError> {
        let own = own.then_some(slot);
        let n = self.n as usize;
        let Some((held, k)) = self.helpers(cx, bar) else {
            return unsure(cx, seat, own, (0, group));
        };
        // Nothing left to tap: the cost cannot be paid (CR 118.3).
        if k < n {
            return Ok((0, group));
        }
        if limit::over(Limit::Sets, n > TAP_SET_MAX || sets(k, n) > SETS_MAX)
            || limit::over(Limit::Peers, group.count_ones() as usize > PEERS)
        {
            return unsure(cx, seat, own, (0, group));
        }
        let held = held.get(..k).unwrap_or(&[]);
        let (made, m) = made_by(cx, seat, (slot, at, group), false)?;
        let made = made.get(..m).unwrap_or(&[]);
        let (approx, mut open, mut dead) = (cx.env.mana_approx, group, 0u64);
        // Those some set may pay for once the uses its walk may have missed are added.
        let (more, mut doubt) = (More::of(cx, seat, bar)?, 0u64);
        let bound = |cx: &mut Ctx<'_, '_, J, L, G, C>, open: u64, set, s: &Supply| {
            let (tapped, lost) = after(own, set, bar);
            let who = (seat, life, bar);
            more.may_pay(cx, who, (&tapped, &lost), (s, open), |s| {
                (made.iter().filter(|a| a.pays(s, total, admit))).fold(0, |m, a| m | a.bit)
            })
        };
        let strike = |open: &mut u64, s: &Supply| strike(made, open, s, (total, admit));
        let (mut turn, mut again) = (0usize, false);
        some_set(held, None, n, &mut |set| {
            // The first set pays for most: only when it does not, ask what no set can
            // pay for, the seat's mana with nothing tapped but the source.
            if turn == 1 {
                let mut s = Supply::of([0; unit::CELLS]);
                let mut met = Met::new();
                let none = [None; TAP_SET_MAX];
                supply(cx, seat, (own, none, life), bar, (&mut s, &mut met))?;
                if met.alts().is_none() {
                    dead = open;
                    strike(&mut dead, &s);
                    dead &= !bound(cx, dead, none, &s)?;
                    open &= !dead;
                }
            }
            turn += 1;
            if open == 0 {
                return Ok(true);
            }
            let (mut s, mut met) = (Supply::of([0; unit::CELLS]), Met::new());
            supply(cx, seat, (own, set, life), bar, (&mut s, &mut met))?;
            again |= met.alts().is_some();
            let all = strike(&mut open, &s);
            if !all {
                doubt |= bound(cx, open, set, &s)?;
            }
            Ok::<_, StepError>(all)
        })?;
        if open != 0 && again {
            // The walk pairs a tap cost with a helper before it knows the total.
            if limit::over(Limit::Walks, turn * OTHERWISE > WALKS) {
                return unsure(cx, seat, own, (group & !open & !dead, open | dead));
            }
            some_set(held, None, n, &mut |set| {
                let (mut s, mut met) = (Supply::of([0; unit::CELLS]), Met::new());
                supply(cx, seat, (own, set, life), bar, (&mut s, &mut met))?;
                let (tapped, lost) = after(own, set, bar);
                let who = (
                    seat,
                    Tapped([bar.reserved(), None], &tapped),
                    Some(&lost),
                    bar.outer_reserved(),
                );
                pays_for_taps(cx, who, bar.spends(life), &met, &mut |s| {
                    strike(&mut open, s)
                })
            })?;
        }
        let live = group & !open & !dead;
        if cx.env.mana_approx != approx {
            return unsure(cx, seat, own, (live, open | dead));
        }
        // Engine point (CR 601.2g, 605.3a): a short supply is taken for the whole of it.
        if gx_state::mutant::on("pay-window-missed-taps-unsaid") {
            doubt = 0;
        }
        // In doubt it is live, not neither: the caller's own test trusts the same walks.
        Ok((live | (open & doubt), dead | (open & !doubt)))
    }
}

/// What [`judge`] says where it did not decide `rest`: that the total stays payable after
/// `live`, and after `rest` too where a walk may be short, since the caller's own test trusts
/// the same walks. A walk may be short beside a source, `own` left out, whose cost taps two
/// or more: it lets such a cost take only permanents that make no mana
/// (`potential::legs::convert`; #6408).
fn unsure<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    own: Option<u16>,
    (live, rest): (u64, u64),
) -> Result<(u64, u64), StepError> {
    let (prog, mut short) = (cx.env.derive.prog, false);
    walk(cx, seat, true, true, |cx, s, mut want| {
        let at = plain::face_of(cx.g, &*cx.d, prog, s);
        while want != 0 && own != Some(s) {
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
    Ok((if short { live | rest } else { live }, 0))
}

/// What the abilities `group` of `slot` add, one entry each, with their mana cost when
/// `priced`.
pub(super) fn made_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, at, mut group): (u16, Option<(u16, u8)>, u64),
    priced: bool,
) -> Result<([Made; PEERS], usize), StepError> {
    let (mut out, mut m, prog) = ([Made::NONE; PEERS], 0usize, cx.env.derive.prog);
    while group != 0 {
        let i = group.trailing_zeros() as u8;
        group &= group - 1;
        let (Some((ab, _)), Some(e)) =
            (plain::ability_in(&*cx.d, prog, at, slot, i), out.get_mut(m))
        else {
            break;
        };
        *e = made_of(cx, (seat, slot), (1u64 << i, &ab), priced)?;
        m += 1;
    }
    Ok((out, m))
}

/// What `ab` of `slot` adds, under `bit`, with its mana cost when `priced`.
pub(super) fn made_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (bit, ab): (u64, &Ability<'_>),
    priced: bool,
) -> Result<Made, StepError> {
    let mut e = Made { bit, ..Made::NONE };
    let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
    match each::shape(ab, src.1) {
        Some(x) => e.each = Some((x.key, x.mask, x.n)),
        None => merge_all(cx, &mut e.cells, ab, seat, Some(slot), src),
    }
    if priced && ab.cost != [0; 8] {
        e.cost = Some((ab.cost, coupled::own_cost_admit(cx, slot)?));
    }
    // CR 605.1b: a "sacrifice" mana trigger's units come with it.
    if priced && costs::sacrifices_self(ab) {
        manatrig::sacrifice_units(cx, seat, slot, &mut e.cells)?;
    }
    Ok(e)
}

/// The slots tapped once an ability has tapped `set` and, by its `{T}`, `own`, and
/// `bar`'s [`Lost`] set with them.
pub(super) fn after(
    own: Option<u16>,
    set: [Option<u16>; TAP_SET_MAX],
    bar: &Bar,
) -> ([u32; SLOT_WORDS], Lost) {
    let mut tapped = [0u32; SLOT_WORDS];
    let mut lost = bar.lost.unwrap_or([0; 2 * SLOT_WORDS]);
    // Engine point (CR 118.3, 118.10): what the cost taps can still pay another cost.
    let set = if gx_state::mutant::on("pay-window-helper-taps-twice") {
        [None; TAP_SET_MAX]
    } else {
        set
    };
    for c in set.into_iter().flatten().chain(own) {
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

/// The seat's potential once an ability has tapped `set` and `own` and paid `life`.
pub(super) fn supply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (own, set, life): (Option<u16>, [Option<u16>; TAP_SET_MAX], u32),
    bar: &Bar,
    (s, met): (&mut Supply, &mut Met),
) -> Result<(), StepError> {
    let (tapped, lost) = after(own, set, bar);
    let how = (
        Tapped([bar.reserved(), None], &tapped),
        Some(&lost),
        bar.outer_reserved(),
    );
    try_potential_into_without_life(cx, seat, how, bar.spends(life), (s, Some(met), None))
}
