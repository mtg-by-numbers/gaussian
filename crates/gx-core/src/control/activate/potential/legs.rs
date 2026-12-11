//! `gx-core::control::activate::potential::legs`: per-walk candidate budgeting
//! for object-consuming mana ability cost legs (CR 605.1a, 601.2g, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Future consumption pools (#3783: tap-other, graveyard-exile) extend
//! [`is_pool_leg`], [`Pools`], [`Pools::excluded`], and [`Pools::mark`].

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::derive::{Buffer, Program, ViewId};

use super::alts::Alts;
use super::slot::{LifeBudget, emit_pool_unit, life_cost};
use super::{Ctx, GameStore, StepError, chosen_ty};
use crate::control::activate::bar::{self, Lost};
use crate::control::activate::{SLOT_WORDS, bits, costs, plain, try_ready};
use crate::mana::Supply;

/// Whether leg kind `k` is a pool-budgeted object-consuming leg.
#[inline]
pub(super) const fn is_pool_leg(kind: u8) -> bool {
    matches!(kind, leg::SACRIFICE | leg::SACRIFICE_OTHER)
}
/// Whether `ab` carries any pool-budgeted cost leg.
#[inline]
pub(super) fn has_pool_leg(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| is_pool_leg(l.kind))
}

/// Per-walk budget combining life and lazily initialized consumption pools
/// (plain-land walks stay `None` and never zero the slot bitsets).
pub(super) struct Budget {
    pub(super) life: LifeBudget,
    legs_touched: bool,
    pools: Option<Pools>,
}
impl Budget {
    #[inline]
    pub(super) const fn new(extra_life: u32) -> Self {
        Self {
            life: LifeBudget::new(extra_life),
            legs_touched: false,
            pools: None,
        }
    }
    #[inline]
    pub(super) const fn touched(&self) -> bool {
        self.life.touched || self.legs_touched
    }
    #[inline]
    fn can_self_sac(&self, slot: u16) -> bool {
        self.pools.as_ref().is_none_or(|p| !bit(&p.sac, slot))
    }
    #[inline]
    pub(super) fn tap_fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        who: (u8, u16),
        (ab, life, pooled, self_sac): (&Ability<'_>, u32, bool, bool),
        lost: Option<&Lost>,
    ) -> Result<bool, StepError> {
        Ok((!self_sac || self.can_self_sac(who.1))
            && self.life.fits(cx, who.0, life)
            && (!pooled || self.claim(cx, who, (ab, lost), (1, false))? != 0))
    }
    #[inline]
    pub(super) fn finish_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        who: (u8, u16, Option<(u16, u8)>),
        (max_life, self_sac, mask): (u32, bool, u64),
        lost: Option<&Lost>,
    ) -> Result<(), StepError> {
        self.life.charge(max_life);
        if self_sac || mask != 0 {
            self.commit_tap(cx, who, (self_sac, mask), lost)?;
        }
        Ok(())
    }
    #[cold]
    fn commit_tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot, at): (u8, u16, Option<(u16, u8)>),
        (self_sac, mut mask): (bool, u64),
        lost: Option<&Lost>,
    ) -> Result<(), StepError> {
        if self_sac {
            set_bit(&mut self.pools.get_or_insert(Pools::EMPTY).sac, slot);
        }
        let prog = cx.env.derive.prog;
        while mask != 0 {
            let i0 = mask.trailing_zeros() as u8;
            mask &= mask - 1;
            if let Some((ab0, _)) = plain::ability_in(&*cx.d, prog, at, slot, i0) {
                let _ = take_same(&*cx.d, prog, (slot, at), ab0.costs, &mut mask);
                let _ = self.claim(cx, (seat, slot), (&ab0, lost), (1, true))?;
            }
        }
        Ok(())
    }
    /// Claims up to `cap` activations of `ab`'s pool legs (dry-run when `!commit`).
    #[cold]
    fn claim<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot): (u8, u16),
        (ab, lost): (&Ability<'_>, Option<&Lost>),
        (cap, commit): (u16, bool),
    ) -> Result<u16, StepError> {
        self.legs_touched = true;
        let self_sac = costs::sacrifices_self(ab);
        let barred = !self.can_self_sac(slot) || lost.is_some_and(|l| bar::lost_bit(l, 0, slot));
        if cap == 0 || (self_sac && barred) {
            return Ok(0);
        }
        cx.pull(ViewId::Chars)?;
        cx.pull(ViewId::SbaCand)?;
        let (who, mut trial) = ((seat, slot), self.pools.unwrap_or(Pools::EMPTY));
        let p = if commit {
            self.pools.get_or_insert(Pools::EMPTY)
        } else {
            &mut trial
        };
        let mut it = ab.costs.iter().filter(|l| is_pool_leg(l.kind));
        let Some(first) = it.next() else { return Ok(0) };
        let reps = if it.next().is_none() {
            claim_leg(cx, who, (ab, first, lost), cap, p)
        } else {
            let mut n = 0u16;
            while n < cap {
                let mut t = *p;
                let miss = |l: &Leg| {
                    is_pool_leg(l.kind) && claim_leg(cx, who, (ab, l, lost), 1, &mut t) == 0
                };
                if ab.costs.iter().any(miss) {
                    break;
                }
                (*p, n) = (t, n + 1);
            }
            n
        };
        if commit && reps > 0 && self_sac {
            set_bit(&mut p.sac, slot);
        }
        Ok(reps)
    }
}

/// Consumed-slot bitsets for one potential walk (CR 118.10).
#[derive(Clone, Copy)]
struct Pools {
    sac: [u32; SLOT_WORDS],
    sac_sources: [u32; SLOT_WORDS],
}
impl Pools {
    const EMPTY: Self = Self {
        sac: [0; SLOT_WORDS],
        sac_sources: [0; SLOT_WORDS],
    };
    fn excluded(&self, lost: Option<&Lost>, kind: u8, slot: u16, cand: u16) -> bool {
        is_pool_leg(kind)
            && (bit(&self.sac, cand)
                || lost.is_some_and(|l| bar::lost_bit(l, 0, cand))
                || (bit(&self.sac, slot) && bit(&self.sac_sources, cand)))
    }
    fn mark(&mut self, kind: u8, cand: u16, source: u16) {
        if is_pool_leg(kind) {
            set_bit(&mut self.sac, cand);
            set_bit(&mut self.sac_sources, source);
        }
    }
}

fn take_same<D: Buffer + ?Sized>(
    d: &D,
    prog: &dyn Program,
    (slot, at): (u16, Option<(u16, u8)>),
    want: &[Leg],
    mask: &mut u64,
) -> u64 {
    let (mut same, mut scan) = (0u64, *mask);
    while scan != 0 {
        let j = scan.trailing_zeros() as u8;
        scan &= scan - 1;
        if plain::ability_in(d, prog, at, slot, j).is_some_and(|(ab, _)| ab.costs == want) {
            *mask &= !(1u64 << j);
            same |= 1u64 << j;
        }
    }
    same
}

fn pool_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ab: &Ability<'_>,
    life: &mut LifeBudget,
) -> (u16, u32) {
    let one = |l: &Leg| matches!(l.kind, leg::REQUIRES_CONTROL | leg::REQUIRES_SAME_NAME);
    let lim = if costs::sacrifices_self(ab) || ab.costs.iter().any(one) {
        1
    } else {
        u16::MAX
    };
    let lc = life_cost(ab);
    let cap = match lc {
        0 => lim,
        c if life.fits(cx, seat, c) => u16::try_from(life.rem() / c).unwrap_or(lim).min(lim),
        _ => 0,
    };
    (cap, lc)
}

/// Evaluates and emits `!tap` pool-legged mana abilities in `mask`.
#[cold]
pub(super) fn emit_pools<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, Option<(u16, u8)>),
    (mut mask, lost): (u64, Option<&Lost>),
    budget: &mut Budget,
    s: &mut Supply,
) -> Result<bool, StepError> {
    let (prog, mut chosen, mut any) = (cx.env.derive.prog, None, false);
    while mask != 0 {
        let i0 = mask.trailing_zeros() as u8;
        mask &= mask - 1;
        let Some((ab0, _)) = plain::ability_in(&*cx.d, prog, at, slot, i0) else {
            continue;
        };
        if !try_ready(cx, seat, slot, &ab0, true)? {
            continue;
        }
        let mut peers = take_same(&*cx.d, prog, (slot, at), ab0.costs, &mut mask);
        let (mut n, mut alt) = (1u8, Alts::new());
        while peers != 0 {
            let j = peers.trailing_zeros() as u8;
            peers &= peers - 1;
            if let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, j)
                && try_ready(cx, seat, slot, &ab, true)?
            {
                n += 1;
                let ch = *chosen.get_or_insert_with(|| chosen_ty(cx, slot));
                if n == 2 {
                    alt.note(cx, seat, &ab0, ch);
                }
                alt.note(cx, seat, &ab, ch);
            }
        }
        let (cap, lc) = pool_cap(cx, seat, &ab0, &mut budget.life);
        let who = (seat, slot);
        let reps = budget.claim(cx, who, (&ab0, lost), (cap, true))?;
        budget.life.charge(u32::from(reps).saturating_mul(lc));
        any |= reps > 0;
        for _ in 0..reps {
            emit_pool_unit(cx, who, (&ab0, n, &alt, chosen), s);
        }
    }
    Ok(any)
}

fn bit(set: &[u32; SLOT_WORDS], slot: u16) -> bool {
    set.get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0)
}
fn set_bit(set: &mut [u32; SLOT_WORDS], slot: u16) {
    if let Some(w) = set.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

fn claim_leg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (ab, l, lost): (&Ability<'_>, &Leg, Option<&Lost>),
    cap: u16,
    pools: &mut Pools,
) -> u16 {
    let who: costs::Who = (seat, slot, costs::removes_self(ab), None, None);
    let (mut cands, mut total) = ([0u32; SLOT_WORDS], 0u16);
    costs::each_unordered(cx, l, who, |cand| {
        if !pools.excluded(lost, l.kind, slot, cand) {
            set_bit(&mut cands, cand);
            total = total.saturating_add(1);
        }
        true
    });
    let reps = total.checked_div(l.n).unwrap_or(0).min(cap);
    let (v, mut rem) = (&cx.d.view(), reps.saturating_mul(l.n));
    let all = rem >= total;
    for pass in 0..3u8 {
        for c in bits(&cands) {
            if rem == 0 {
                return reps;
            }
            let has_mana = act_sets::has_mana(act_sets::masks(v, usize::from(c)));
            if all || u8::from(has_mana) * (1 + u8::from(c != slot)) == pass {
                pools.mark(l.kind, c, slot);
                rem -= 1;
            }
        }
    }
    reps
}
