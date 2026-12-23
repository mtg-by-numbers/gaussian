//! `gx-core::control::activate::tap_cost::due`: a payment window the pool already pays,
//! for an activation that still has permanents to tap (CR 601.2g, 601.2h, 602.2b, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "A tap
//! in the cost comes after the mana".
//!
//! With the mana in the pool no mana ability can make the total unpayable by what it
//! adds, but one can take a permanent the tap cost needs, by its own `{T}` or as its
//! cost, or spend the pool on its own mana cost. The window lists it only when some set
//! as large as the tap cost stays out of its way.

use super::super::{plain, potential::has_tap_pool};
use super::*;

impl TapCost {
    /// Of the mana abilities `listed` of the permanent in `slot`, those this cost and
    /// `total`, which the pool pays, can still be paid after. Where there are too many
    /// sets to try, it is listed.
    #[cold]
    #[inline(never)]
    pub(in crate::control::activate) fn due_after<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        (slot, mut listed): (u16, u64),
        bar: &Bar,
        how: (&WidePips, u128),
    ) -> Result<u64, StepError> {
        let prog = cx.env.derive.prog;
        let (at, mut out) = (plain::face_of(cx.g, &*cx.d, prog, slot), listed);
        while listed != 0 {
            let i = listed.trailing_zeros() as u8;
            listed &= listed - 1;
            if let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, i)
                && !self.due_beside(cx, seat, (slot, at, i, &ab), bar, how)?
            {
                out &= !(1u64 << i);
            }
        }
        Ok(out)
    }

    /// [`Self::due_after`] for ability `i` of `slot`, `ab`.
    fn due_beside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        (slot, at, i, ab): (u16, Option<(u16, u8)>, u8, &Ability<'_>),
        bar: &Bar,
        (total, admit): (&WidePips, u128),
    ) -> Result<bool, StepError> {
        let n = self.n as usize;
        let spent = ab.tap || costs::removes_self(ab);
        let (mut held, mut k) = ([0u16; GUARD_MAX], 0usize);
        for c in bits(&self.cands).filter(|&c| !(spent && c == slot)) {
            let Some(x) = held.get_mut(k) else {
                return Ok(true);
            };
            *x = c;
            k += 1;
        }
        if k < n {
            return Ok(false);
        }
        let mut own = ab.costs.iter().filter(|l| {
            matches!(
                l.kind,
                leg::TAP_UNTAPPED | leg::SACRIFICE | leg::SACRIFICE_OTHER
            )
        });
        let (leg, more) = (own.next(), own.next().is_some());
        if (leg.is_none() && ab.cost == [0; 8]) || more || n > TAP_SET_MAX || sets(k, n) > SETS_MAX
        {
            return Ok(true);
        }
        let mut takes = [0u32; SLOT_WORDS];
        if let Some(l) = leg {
            costs::each_unordered(cx, l, (seat, slot, spent, None, None), |c| {
                if let Some(w) = takes.get_mut(usize::from(c) / 32) {
                    *w |= 1 << (c % 32);
                }
                true
            });
        }
        let need = leg.map_or(0, |l| u32::from(l.n));
        some_set(held.get(..k).unwrap_or(&[]), None, n, &mut |set| {
            let mut kept = [0u32; SLOT_WORDS];
            for c in set.into_iter().flatten() {
                if let Some(w) = kept.get_mut(usize::from(c) / 32) {
                    *w |= 1 << (c % 32);
                }
            }
            let left = takes.iter().zip(&kept).map(|(t, k)| (t & !k).count_ones());
            if left.sum::<u32>() < need {
                return Ok(false);
            }
            if ab.cost == [0; 8] {
                return Ok(true);
            }
            let bar = bar.only_keeping(&kept);
            if sacrifice::try_keeps(cx, seat, &bar, (slot, ab), (total, admit))? {
                return Ok(true);
            }
            // The walk may have paired a tap cost with another permanent, or `slot`, tapped,
            // may still be given up; with neither, its answer stands.
            if !ab.tap && !has_tap_pool(cx, seat)? {
                return Ok(false);
            }
            Ok(pairing::again(cx, seat, (slot, at, 1 << i), &bar, (total, admit))? != 0)
        })
    }
}
