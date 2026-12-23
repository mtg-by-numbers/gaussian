//! `gx-core::control::activate::tap_cost::more`: the most mana a seat's tap costs could
//! still add, where a supply walk may count them short (CR 601.2g, 605.3a, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "A tap
//! gives up the source's other abilities".
//!
//! A walk lets a tap cost of two or more take only permanents that make no mana of their
//! own, and lets only one of several costs of one trade such a permanent for its unit
//! (`potential::legs::convert`, `potential::one_pay`). So its supply can be short, and "it
//! does not pay" is no proof. [`More::may_pay`] is a bound from above: the seat's mana
//! without the sources that have such a cost, and beside it every use the untapped
//! permanents allow each of them, its mana of any type it can make. Few permanents make
//! mana and can pay a cost as well: then each is counted once, else twice, so the bound
//! says "may pay" of more than can be paid, never of less.

use core::cell::Cell;

use super::super::potential::{chosen_ty, each, merge_all, takes_untapped};
use super::super::{Met, SkipSlots, bar::Lost, pay, plain, try_potential_into_without_life, walk};
use super::*;
use crate::mana::{self, Supply};
use gx_state::event::mana as unit;
use gx_state::mutant::limit::{self, Limit};
use gx_view::act_sets;
use gx_view::derive::Buffer;

/// Tap costs read; past them the bound is not known.
const COSTS: usize = 16;
/// Mana creatures a cost may tap, and choices of how often each cost is used, that
/// [`More::bound`] tells apart; past them a creature may count twice.
const HELPERS: usize = 6;
const WAYS: u32 = 64;
/// The key of mana no restriction narrows and any cost takes (CR 106.6, 107.4h).
const PLAIN: u16 = unit::key(0, unit::NO_TYPE, unit::SNOW | unit::GENERIC);

/// Units, and the restriction key and types each can be.
type Made = (u32, (u16, u8));

/// The key and type of a mana word.
const fn of_word(w: u32) -> (u16, u8) {
    let k = unit::key_of(w);
    let bare = unit::key(unit::class(k), unit::NO_TYPE, unit::attr(k));
    (bare, 1 << unit::ty(k))
}

/// The set of `slot`.
fn slot_set(slot: Option<u16>) -> [u32; SLOT_WORDS] {
    let mut out = [0; SLOT_WORDS];
    // Engine point (CR 118.3): another cost can tap it first.
    if let Some(c) = slot
        && !gx_state::mutant::on("pay-window-reserved-source-taps-again")
        && let Some(w) = out.get_mut(usize::from(c) / 32)
    {
        *w |= 1 << (c % 32);
    }
    out
}

/// A unit that can be what either can: of two keys, one no restriction narrows.
const fn either(a: (u16, u8), b: (u16, u8)) -> (u16, u8) {
    match (a.1, b.1) {
        (0, _) => b,
        (_, 0) => a,
        _ if a.0 == b.0 => (a.0, a.1 | b.1),
        _ => (PLAIN, a.1 | b.1),
    }
}

/// What `ab` of the permanent in `slot` adds: each unit of any type of the mask.
fn made_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> Made {
    let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
    if let Some(x) = each::shape(ab, src.1) {
        return (u32::from(x.n), (x.key, x.mask));
    }
    let mut cells = [0u32; unit::CELLS];
    merge_all(cx, &mut cells, ab, seat, Some(slot), src);
    (cells.iter().filter(|&&w| unit::count(w) != 0)).fold((0, (0, 0)), |a, &w| {
        let one = (u32::from(unit::count(w)), of_word(w));
        (a.0 + one.0, either(a.1, one.1))
    })
}

/// The uses of one source's tap cost, or its own `{T}` with no other permanent tapped.
#[derive(Clone, Copy)]
struct Use {
    cands: [u32; SLOT_WORDS],
    /// Permanents one use takes of `cands`.
    n: u32,
    /// The most units one use makes, each of `key` and of any type of the mask.
    units: u32,
    made: (u16, u8),
    /// The source, when the cost has `{T}`: one use, while it is untapped.
    own: Option<u16>,
}

/// The abilities of a seat whose cost taps other permanents.
pub(super) struct More {
    uses: [Use; COSTS],
    n: usize,
    /// The sources they are of.
    of: [u32; SLOT_WORDS],
    /// One was not read: too many, or an unknown yield.
    unread: bool,
    /// Leaving the sources out of a walk may lose mana: one has an ability not read
    /// here, or a cost of another kind may take a permanent.
    mixed: bool,
    /// One has a feature [`More::bound`] does not tell apart: mana or another part in its
    /// cost, or more than one unit. Each use then counts by itself.
    rough: bool,
    /// Permanents no cost here can tap: the source of the ability being activated, when
    /// its own `{T}` is still to be paid (CR 118.3, 602.2b).
    out: [u32; SLOT_WORDS],
    /// Walks left to tell which mana creatures the costs tap.
    walks: Cell<u32>,
}

/// A walk's skip without the sources of [`More`].
#[derive(Clone, Copy)]
struct Without<'a>(Option<u16>, &'a [u32; SLOT_WORDS], &'a [u32; SLOT_WORDS]);

impl SkipSlots for Without<'_> {
    fn skipped(&self, slot: u16) -> bool {
        self.0 == Some(slot) || has(self.1, slot)
    }
    fn tapped(&self, slot: u16) -> bool {
        has(self.2, slot)
    }
}

impl More {
    /// Those of `seat`, less the source `bar` reserves.
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        bar: &Bar,
    ) -> Result<Self, StepError> {
        let none = Use {
            cands: [0; SLOT_WORDS],
            n: 1,
            units: 0,
            made: (PLAIN, 0),
            own: None,
        };
        let mut out = Self {
            uses: [none; COSTS],
            n: 0,
            of: [0; SLOT_WORDS],
            unread: false,
            mixed: false,
            rough: false,
            out: slot_set(bar.reserved()),
            walks: Cell::new(64),
        };
        walk(cx, seat, true, true, |cx, slot, want| {
            if bar.reserved() != Some(slot) {
                out.read(cx, seat, slot, want)?;
            }
            Ok(true)
        })?;
        Ok(out)
    }

    /// Reads the mana abilities `want` of `slot`.
    fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        want: u64,
    ) -> Result<(), StepError> {
        let prog = cx.env.derive.prog;
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        let (mut taps, mut own, mut other) = (false, (0u32, (0u16, 0u8)), false);
        for i in (0..64u8).filter(|i| want >> i & 1 != 0) {
            let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, i) else {
                break;
            };
            if !ab.mana {
                continue;
            }
            self.mixed |= takes_untapped(&ab);
            let leg = ab.costs.iter().find(|l| l.kind == leg::TAP_UNTAPPED);
            if leg.is_none() && !ab.tap {
                other = true;
                continue;
            }
            let made = made_of(cx, (seat, slot), &ab);
            let Some(l) = leg else {
                // Its own `{T}`: read only for a source that also has a tap cost.
                other |= made.0 == 0;
                own = (own.0.max(made.0), either(own.1, made.1));
                continue;
            };
            taps = true;
            self.rough |= made.0 > 1 || ab.cost != [0; 8] || ab.costs.len() > 1;
            let (n, by) = (u32::from(l.n), ab.tap.then_some(slot));
            match TapCost::of(cx, (seat, slot), &ab)? {
                Some(c) if n != 0 && made.0 != 0 => self.add(c.cands, n, made, by),
                _ => self.unread = true,
            }
        }
        if taps {
            self.mixed |= other;
            if let Some(w) = self.of.get_mut(usize::from(slot) / 32) {
                *w |= 1 << (slot % 32);
            }
            if own.0 != 0 {
                // One `{T}`, one use: of the cost while it can be paid, else its own.
                for u in self.uses.iter_mut().filter(|u| u.own == Some(slot)) {
                    (u.units, u.made) = (u.units.max(own.0), either(u.made, own.1));
                }
                self.add([0; SLOT_WORDS], 0, own, Some(slot));
            }
        }
        Ok(())
    }

    /// Adds a cost: those of one set of candidates share its permanents, so they are one,
    /// of the most units.
    fn add(&mut self, mut cands: [u32; SLOT_WORDS], n: u32, (units, made): Made, own: Option<u16>) {
        for (c, o) in cands.iter_mut().zip(&self.out) {
            *c &= !o;
        }
        let same = |e: &&mut Use| e.cands == cands && e.n == n && e.own == own;
        if let Some(e) = self.uses.iter_mut().take(self.n).find(same) {
            (e.units, e.made) = (e.units.max(units), either(e.made, made));
        } else if let Some(e) = self.uses.get_mut(self.n) {
            *e = Use {
                cands,
                n,
                units,
                made,
                own,
            };
            self.n += 1;
        } else {
            limit::hit(Limit::Costs);
            self.unread = true;
        }
    }

    /// How often each of `uses` the permanents not in `tapped` allow, and whether some use
    /// of a tap cost is among them.
    fn left(&self, tapped: &[u32; SLOT_WORDS]) -> ([u32; COSTS], bool) {
        let (mut out, mut taps) = (self.most_uses(tapped), false);
        // A source's costs with `{T}` come before its own `{T}`: one use of the two.
        let mut by = None;
        for (u, o) in self.uses.iter().take(self.n).zip(&mut out) {
            if u.n == 0 && u.own == by {
                *o = 0;
            } else if u.n != 0 && *o != 0 {
                (taps, by) = (true, u.own.or(by));
            }
        }
        (out, taps)
    }

    /// Which of the abilities `open` may keep the total payable for `seat` with `tapped`
    /// tapped, `lost` barred and `life` paid: those `pays` says of the bound. `s` is what
    /// the walk says there, which pays for none of them.
    pub(super) fn may_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        who: (u8, u32, &Bar),
        (tapped, lost): (&[u32; SLOT_WORDS], &Lost),
        (s, open): (&Supply, u64),
        pays: impl Fn(&Supply) -> u64,
    ) -> Result<u64, StepError> {
        if self.unread {
            return Ok(open);
        }
        if !self.left(tapped).1 {
            return Ok(0);
        }
        if self.mixed {
            return Ok(self.at_most(tapped, (s, open), &pays));
        }
        // The permanents that make mana the walk without these sources counts.
        let (mut makes, mut rough) = ([0u32; SLOT_WORDS], self.rough);
        for c in self.uses.iter().flat_map(|u| bits(&u.cands)) {
            if act_sets::has_mana(&cx.d.view(), usize::from(c))
                && let Some(w) = makes.get_mut(usize::from(c) / 32)
            {
                *w |= 1 << (c % 32);
                // One that cannot be tapped for its own mana (CR 302.6) is not told apart.
                rough |= !has(tapped, c) && !pay::can_tap(cx, c);
            }
        }
        let mut alts = false;
        let got = self.bound((tapped, &makes), (open, !rough), &pays, &mut |gone| {
            let (s, alt) = self.without(cx, who, (tapped, lost), gone)?;
            alts |= alt;
            Ok::<_, StepError>(s)
        })?;
        // The walk could choose otherwise: its supply is no bound.
        Ok(if alts { open } else { got })
    }

    /// Those of `open` that `pays` says of `s` and every use by itself.
    fn at_most(
        &self,
        tapped: &[u32; SLOT_WORDS],
        (s, open): (&Supply, u64),
        pays: &impl Fn(&Supply) -> u64,
    ) -> u64 {
        let all = self.beside(s, &self.left(tapped).0);
        all.map_or(open, |s| pays(&s) & open)
    }

    /// Those of `open` the seat may pay for: `supply` is its mana without these sources
    /// and with the given permanents tapped too, `makes` the permanents that mana is of.
    /// A mana creature that has to be tapped for the costs, as no other permanent is left
    /// for them, makes none; past [`HELPERS`], [`WAYS`] or the walks, or unless `exact`, it counts twice.
    fn bound<E>(
        &self,
        (tapped, makes): (&[u32; SLOT_WORDS], &[u32; SLOT_WORDS]),
        (open, exact): (u64, bool),
        pays: &impl Fn(&Supply) -> u64,
        supply: &mut impl FnMut(&[u16]) -> Result<Supply, E>,
    ) -> Result<u64, E> {
        let alone = supply(&[])?;
        let most = self.at_most(tapped, (&alone, open), pays);
        let max = self.most_uses(tapped);
        let ways = max.iter().fold(1u32, |n, &m| n.saturating_mul(m + 1));
        let Some((source, k, others)) = self.helpers(tapped, makes) else {
            return Ok(most);
        };
        if most == 0 || !exact || limit::over(Limit::Ways, ways > WAYS) {
            return Ok(most);
        }
        let source = source.get(..k).unwrap_or(&[]);
        let mut got = 0u64;
        for set in 0..1u32 << source.len() {
            let mut own = None;
            for way in 0..ways {
                let Some((uses, short)) = self.way(way, &max, &others) else {
                    continue;
                };
                if short != set.count_ones() {
                    continue;
                }
                if own.is_none() {
                    let (mut gone, mut n) = ([0u16; HELPERS], 0usize);
                    let picked = source.iter().enumerate().filter(|(i, _)| set >> i & 1 != 0);
                    for ((_, &c), g) in picked.zip(&mut gone) {
                        (*g, n) = (c, n + 1);
                    }
                    own = Some(if n == 0 {
                        alone
                    } else if limit::over(Limit::Ways, self.walks.get() == 0) {
                        return Ok(most);
                    } else {
                        self.walks.set(self.walks.get() - 1);
                        supply(gone.get(..n).unwrap_or(&[]))?
                    });
                }
                let s = own.as_ref().and_then(|s| self.beside(s, &uses));
                got |= s.map_or(most, |s| pays(&s) & most);
                if got == most {
                    return Ok(got);
                }
            }
        }
        Ok(got)
    }

    /// The permanents not in `tapped` some cost can take: those of `makes` that are none
    /// of these sources, how many, and the others. `None` past [`HELPERS`] of the first.
    #[allow(clippy::type_complexity)]
    fn helpers(
        &self,
        tapped: &[u32; SLOT_WORDS],
        makes: &[u32; SLOT_WORDS],
    ) -> Option<([u16; HELPERS], usize, [u32; SLOT_WORDS])> {
        let (mut source, mut k) = ([0u16; HELPERS], 0usize);
        let (mut first, mut others) = ([0u32; SLOT_WORDS], [0u32; SLOT_WORDS]);
        for u in self.uses.iter().take(self.n) {
            for c in bits(&u.cands).filter(|&c| !has(tapped, c)) {
                let own = has(makes, c) && !has(&self.of, c);
                let into = if own { &mut first } else { &mut others };
                *into.get_mut(usize::from(c) / 32)? |= 1 << (c % 32);
            }
        }
        for c in bits(&first) {
            if limit::over(Limit::Helpers, k == HELPERS) {
                return None;
            }
            *source.get_mut(k)? = c;
            k += 1;
        }
        Some((source, k, others))
    }

    /// The most uses of each cost by itself.
    fn most_uses(&self, tapped: &[u32; SLOT_WORDS]) -> [u32; COSTS] {
        let mut out = [0u32; COSTS];
        for (u, o) in self.uses.iter().take(self.n).zip(&mut out) {
            let left = u
                .cands
                .iter()
                .zip(tapped)
                .map(|(c, t)| (c & !t).count_ones());
            let k = left.sum::<u32>().checked_div(u.n).unwrap_or(1);
            *o = match u.own {
                Some(c) if has(tapped, c) => 0,
                Some(_) => k.min(1),
                None => k,
            };
        }
        out
    }

    /// Choice `way` of how often each cost is used, and how many of the permanents they
    /// tap are not among `others`; `None` when one source's `{T}` is used twice.
    fn way(
        &self,
        mut way: u32,
        max: &[u32; COSTS],
        others: &[u32; SLOT_WORDS],
    ) -> Option<([u32; COSTS], u32)> {
        let (mut out, mut free, mut need) = ([0u32; COSTS], *others, 0u32);
        let mut spent = [0u32; SLOT_WORDS];
        for ((u, o), m) in self.uses.iter().take(self.n).zip(&mut out).zip(max) {
            (*o, way) = (way % (m + 1), way / (m + 1));
            need = need.saturating_add(o.saturating_mul(u.n));
            if let Some(c) = u.own.filter(|_| *o != 0) {
                let (w, b) = (usize::from(c) / 32, 1u32 << (c % 32));
                if has(&spent, c) {
                    return None;
                }
                *spent.get_mut(w)? |= b;
                *free.get_mut(w)? &= !b;
            }
        }
        let have: u32 = free.iter().map(|w| w.count_ones()).sum();
        Some((out, need.saturating_sub(have)))
    }

    /// `s` and the mana of `uses`; `None` when it has no room for it.
    fn beside(&self, s: &Supply, uses: &[u32; COSTS]) -> Option<Supply> {
        let mut s = *s;
        for (u, k) in self.uses.iter().zip(uses) {
            for _ in 0..k.saturating_mul(u.units) {
                if !s.flex.push_buckets(&[u.made]) {
                    return None;
                }
            }
        }
        Some(s)
    }

    /// The seat's mana with the permanents `gone` tapped too, without the sources of `self`,
    /// and whether the walk could choose otherwise.
    fn without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, life, bar): (u8, u32, &Bar),
        (tapped, lost): (&[u32; SLOT_WORDS], &Lost),
        gone: &[u16],
    ) -> Result<(Supply, bool), StepError> {
        let (mut tapped, mut lost) = (*tapped, *lost);
        for &c in gone {
            let (w, b) = (usize::from(c) / 32, 1u32 << (c % 32));
            let both = [tapped.get_mut(w), lost.get_mut(SLOT_WORDS + w)];
            both.into_iter().flatten().for_each(|t| *t |= b);
        }
        let (mut s, mut met) = (Supply::of([0; unit::CELLS]), Met::new());
        let how = (
            Without(bar.reserved(), &self.of, &tapped),
            Some(&lost),
            bar.outer_reserved(),
        );
        try_potential_into_without_life(cx, seat, how, (life, 0), (&mut s, Some(&mut met), None))?;
        Ok((s, met.alts().is_some()))
    }
}

/// Whether `set` holds `c`.
fn has(set: &[u32; SLOT_WORDS], c: u16) -> bool {
    set.get(usize::from(c) / 32)
        .is_some_and(|w| w >> (c % 32) & 1 != 0)
}

#[cfg(test)]
#[path = "more/tests.rs"]
mod tests;
