//! `gx-core::control::activate::potential::legs`: per-walk candidate budgeting
//! for object-consuming mana ability cost legs (CR 605.1a, 601.2g, 118.10,
//! 302.6, 406.2, 702.51a, 702.66a).
//!
//! A leg that discards or exiles cards from the hand ([`is_hand_leg`]) counts
//! every candidate card but one: a spell cast from the hand has left it before
//! its costs are paid (CR 601.2a, 601.2g-h), and one potential serves every
//! cast and activation of a listing, so the card it keeps back stands for that
//! spell. An activation, or a cast from another zone, is undercounted by that
//! card; never overcounted.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::derive::{Buffer, Program, ViewId};

mod convert;
mod kinds;

use kinds::has_tap_leg;
pub(super) use kinds::{
    has_pool_leg, has_pool_or_ctr, is_free_leg, is_hand_leg, is_per_ab_leg, is_pool_leg,
    uncacheable_leg,
};
pub(crate) use kinds::{shares, takes_hand};

use super::alts::Alts;
use super::energy::EnergyBudget;
use super::slot::{LifeBudget, emit_pool_unit, life_cost, lost_ab};
use super::{Ctx, GameStore, StepError, chosen_ty};
use crate::control::activate::bar::{self, Lost};
use crate::control::activate::walk::decode_overflow_slot;
use crate::control::activate::{SLOT_WORDS, bits, costs, pay, plain, try_ready};
use crate::mana::Supply;

/// A set of slots a supply walk leaves out.
///
/// The two-slot array is the common case (a reserved `{T}` source and the
/// source a cost leg is about to sacrifice); a slot bitmask names any number
/// of them, for the attackers whose tap (CR 508.1f) removes them from the
/// supply an attack cost must be paid from (CR 508.1g-508.1h).
pub(crate) trait SkipSlots: Copy {
    /// Whether `slot` is left out of the walk.
    fn skipped(&self, slot: u16) -> bool;
}

impl SkipSlots for [Option<u16>; 2] {
    #[inline]
    fn skipped(&self, slot: u16) -> bool {
        self.contains(&Some(slot))
    }
}

/// Up to four slots: the permanents an alternative cost taps together (CR
/// 601.2h) leave the supply the mana window is paid from.
impl SkipSlots for [Option<u16>; 4] {
    #[inline]
    fn skipped(&self, slot: u16) -> bool {
        self.contains(&Some(slot))
    }
}

impl SkipSlots for [u32; SLOT_WORDS] {
    #[inline]
    fn skipped(&self, slot: u16) -> bool {
        self.get(usize::from(slot) / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    }
}

/// Object-safe view of [`SkipSlots`] carried by [`Budget`].
pub(super) trait SkipCheck {
    fn skipped(&self, slot: u16) -> bool;
}
impl SkipCheck for Option<u16> {
    fn skipped(&self, slot: u16) -> bool {
        *self == Some(slot)
    }
}
impl<T: SkipSlots> SkipCheck for T {
    fn skipped(&self, slot: u16) -> bool {
        SkipSlots::skipped(self, slot)
    }
}
type Skip<'a> = Option<&'a dyn SkipCheck>;

/// Per-walk budget combining life and lazily initialized consumption pools
/// (plain-land walks stay `None` and never zero the slot bitsets).
pub(super) struct Budget<'a> {
    pub(super) life: LifeBudget,
    energy: EnergyBudget,
    legs_touched: bool,
    skip: Skip<'a>,
    outer_reserved: Option<u16>,
    pools: Option<Pools>,
    /// Set while `convert` counts a source whose tap leg took a counted source.
    converting: bool,
    /// Slots with a ready tap-leg ability no free helper fit.
    starved: [u16; STARVED],
    n_starved: u8,
}
/// Starved tap-leg abilities one walk keeps for `convert` (more are not counted).
const STARVED: usize = 4;
impl<'a> Budget<'a> {
    #[inline]
    pub(super) const fn new(extra_life: u32) -> Budget<'static> {
        Budget {
            life: LifeBudget::new(extra_life),
            energy: EnergyBudget::new(0),
            legs_touched: false,
            skip: None,
            outer_reserved: None,
            pools: None,
            converting: false,
            starved: [0; STARVED],
            n_starved: 0,
        }
    }
    /// The walk with `n` energy counters already claimed by an ability's own
    /// cost (CR 118.10).
    #[inline]
    pub(super) const fn spent_energy(mut self, n: u32) -> Self {
        self.energy = EnergyBudget::new(n);
        self
    }
    #[inline]
    pub(super) fn with_skip(extra_life: u32, skip: &'a dyn SkipCheck, outer: Option<u16>) -> Self {
        Self {
            life: LifeBudget::new(extra_life),
            energy: EnergyBudget::new(0),
            legs_touched: false,
            skip: Some(skip),
            outer_reserved: outer,
            pools: None,
            converting: false,
            starved: [0; STARVED],
            n_starved: 0,
        }
    }
    #[inline]
    pub(super) const fn touched(&self) -> bool {
        self.life.touched || self.energy.touched || self.legs_touched
    }
    /// The objects the walk's legs looked at, when some leg asked.
    #[inline]
    pub(super) fn seen(&self) -> Option<[u32; SLOT_WORDS]> {
        self.pools.as_ref().map(|p| p.seen)
    }
    /// The objects the walk's legs sacrificed, when some leg asked (CR 118.3).
    #[inline]
    pub(super) fn sacked(&self) -> Option<Sacked> {
        self.pools.as_ref().map(|p| Sacked {
            gone: p.sac,
            by: p.by,
        })
    }
    /// Whether a ready tap-leg ability found no free helper.
    #[inline]
    pub(super) const fn starved(&self) -> bool {
        self.n_starved != 0
    }
    #[inline]
    fn can_self_sac(&self, slot: u16) -> bool {
        self.pools.as_ref().is_none_or(|p| !bit(&p.sac, slot))
    }
    #[inline]
    fn can_tap_self(&self, slot: u16) -> bool {
        self.pools.as_ref().is_none_or(|p| !bit(&p.tapped, slot))
    }
    /// Notes `slot` as one whose tap leg no free helper fit.
    fn note_starved(&mut self, slot: u16) {
        let n = usize::from(self.n_starved);
        let last = n.checked_sub(1).and_then(|k| self.starved.get(k));
        if last.is_none_or(|&l| l != slot)
            && let Some(e) = self.starved.get_mut(n)
        {
            *e = slot;
            self.n_starved += 1;
        }
    }
    /// Counts the tap-leg abilities no free helper fit, once the walk is done.
    #[inline]
    pub(super) fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        lost: Option<&Lost>,
        s: &mut Supply,
    ) -> Result<(), StepError> {
        if self.n_starved == 0 {
            return Ok(());
        }
        convert::run(cx, seat, lost, self, s)
    }
    #[inline]
    pub(super) fn tap_fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        who: (u8, u16),
        (ab, (life, energy), pooled, self_sac): (&Ability<'_>, (u32, u32), bool, bool),
        lost: Option<&Lost>,
    ) -> Result<bool, StepError> {
        Ok((!ab.tap || self.can_tap_self(who.1))
            && (!self_sac || self.can_self_sac(who.1))
            && (life == 0 || (self.life.counts(cx, who.0, ab) && self.life.fits(cx, who.0, life)))
            && self.energy.fits(cx, who.0, energy)
            && (!pooled || self.claim_or_starve(cx, who, (ab, lost))?))
    }
    fn claim_or_starve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        who: (u8, u16),
        (ab, lost): (&Ability<'_>, Option<&Lost>),
    ) -> Result<bool, StepError> {
        let hit = self.claim(cx, who, (ab, lost), (1, false))? != 0;
        if !hit && has_tap_leg(ab) {
            self.note_starved(who.1);
        }
        Ok(hit)
    }
    #[inline]
    pub(super) fn finish_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        who: (u8, u16, Option<(u16, u8)>),
        ((max_life, max_energy), self_sac, mask): ((u32, u32), bool, u64),
        lost: Option<&Lost>,
    ) -> Result<(), StepError> {
        self.life.charge(max_life);
        self.energy.charge(max_energy);
        if self_sac || mask != 0 {
            self.commit_tap(cx, who, (self_sac, mask), lost)?;
        }
        Ok(())
    }
    /// Commits one ready `{T}` mana ability (used by `manatrig::bonus`).
    #[inline]
    pub(super) fn commit_single<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot): (u8, u16),
        (ab, (life, energy), pooled, self_sac): (&Ability<'_>, (u32, u32), bool, bool),
        lost: Option<&Lost>,
    ) -> Result<(), StepError> {
        self.life.charge(life);
        self.energy.charge(energy);
        if pooled {
            let _ = self.claim(cx, (seat, slot), (ab, lost), (1, true))?;
        }
        self.mark_self(slot, self_sac, pooled && ab.tap);
        Ok(())
    }
    fn mark_self(&mut self, slot: u16, self_sac: bool, tapped: bool) {
        if self_sac {
            let p = self.pools.get_or_insert(Pools::EMPTY);
            set_bit(&mut p.sac, slot);
            set_bit(&mut p.own_sac, slot);
        }
        if tapped {
            set_bit(&mut self.pools.get_or_insert(Pools::EMPTY).tapped, slot);
        }
    }
    #[cold]
    fn commit_tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot, at): (u8, u16, Option<(u16, u8)>),
        (self_sac, mut mask): (bool, u64),
        lost: Option<&Lost>,
    ) -> Result<(), StepError> {
        let (prog, mut any_tap) = (cx.env.derive.prog, false);
        while mask != 0 {
            let i0 = mask.trailing_zeros() as u8;
            mask &= mask - 1;
            if let Some((ab0, _)) = plain::ability_in(&*cx.d, prog, at, slot, i0) {
                let _ = take_same(&*cx.d, prog, (slot, at), ab0.costs, &mut mask);
                any_tap |= ab0.tap;
                let _ = self.claim(cx, (seat, slot), (&ab0, lost), (1, true))?;
            }
        }
        self.mark_self(slot, self_sac, any_tap);
        Ok(())
    }
    /// Claims up to `cap` activations of the pool legs of `ab`, a coupled
    /// ability of `slot` (`coupled::pooled`), from what the walk's legs left.
    /// None when a leg of the walk sacrificed `slot`, or when this one would
    /// sacrifice a source whose own mana ability sacrifices it (CR 118.3: the
    /// supply already counts that mana).
    #[cold]
    pub(super) fn claim_coupled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot): (u8, u16),
        (ab, lost): (&Ability<'_>, Option<&Lost>),
        cap: u16,
    ) -> Result<u16, StepError> {
        let before = self.pools.unwrap_or(Pools::EMPTY);
        if bit(&before.sac, slot) {
            return Ok(0);
        }
        let reps = self.claim(cx, (seat, slot), (ab, lost), (cap, true))?;
        let after = self.pools.unwrap_or(Pools::EMPTY);
        for (k, (a, b)) in after.sac.iter().zip(&before.sac).enumerate() {
            let mut new = a & !b;
            while new != 0 {
                let c = (k * 32) as u16 + new.trailing_zeros() as u16;
                new &= new - 1;
                if super::coupled::sacs_itself(cx, c)?.is_some() {
                    self.pools = Some(Pools {
                        seen: after.seen,
                        ..before
                    });
                    return Ok(0);
                }
            }
        }
        Ok(reps)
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
        if self.converting {
            return Ok(cap.min(1));
        }
        let self_sac = costs::removes_self(ab);
        let sac_bar = !self.can_self_sac(slot) || lost.is_some_and(|l| bar::lost_bit(l, 0, slot));
        let tap_bar = !self.can_tap_self(slot) || lost.is_some_and(|l| bar::lost_bit(l, 1, slot));
        if cap == 0 || (self_sac && sac_bar) || (ab.tap && tap_bar) {
            return Ok(0);
        }
        cx.pull(ViewId::Chars)?;
        cx.pull(ViewId::SbaCand)?;
        let (who, skip, mut trial) = (
            (seat, slot, self.outer_reserved),
            self.skip,
            self.pools.unwrap_or(Pools::EMPTY),
        );
        let p = if commit {
            self.pools.get_or_insert(Pools::EMPTY)
        } else {
            &mut trial
        };
        let mut it = ab.costs.iter().filter(|l| is_pool_leg(l.kind));
        let Some(first) = it.next() else { return Ok(0) };
        let reps = if it.next().is_none() {
            claim_leg(cx, who, (ab, first, skip, lost), (cap, commit), p)?
        } else {
            claim_multi(cx, who, (ab, skip, lost), cap, p)?
        };
        if commit && reps > 0 && self_sac && !ab.tap {
            set_bit(&mut p.sac, slot);
        }
        if !commit {
            self.pools.get_or_insert(Pools::EMPTY).seen = trial.seen;
        }
        Ok(reps)
    }
}

fn claim_multi<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (u8, u16, Option<u16>),
    (ab, skip, lost): (&Ability<'_>, Skip<'_>, Option<&Lost>),
    cap: u16,
    p: &mut Pools,
) -> Result<u16, StepError> {
    let mut n = 0u16;
    while n < cap {
        let mut t = *p;
        for l in ab.costs.iter().filter(|l| is_pool_leg(l.kind)) {
            if claim_leg(cx, who, (ab, l, skip, lost), (1, true), &mut t)? == 0 {
                p.seen = t.seen;
                return Ok(n);
            }
        }
        (*p, n) = (t, n + 1);
    }
    Ok(n)
}

/// The objects a walk's legs sacrificed (CR 118.3): `gone`, and for up to
/// [`SACKERS`] sources that sacrifice themselves for mana (`coupled::sacs_itself`)
/// the source whose leg took each, as `(taken, taker)`.
#[derive(Clone, Copy)]
pub(super) struct Sacked {
    pub(super) gone: [u32; SLOT_WORDS],
    by: [(u16, u16); SACKERS],
}
impl Sacked {
    /// The source whose leg sacrificed `slot`, when it is one [`Sacked`] names
    /// (never `slot` itself: `(0, 0)` marks an unused entry).
    pub(super) fn by(&self, slot: u16) -> Option<u16> {
        self.by
            .iter()
            .find(|&&(c, t)| c == slot && t != c)
            .map(|&(_, t)| t)
    }
}
/// Sacrificed sources of coupled mana a walk keeps the taker of (more are not).
const SACKERS: usize = 4;

/// Consumed-slot bitsets for one potential walk (CR 118.10).
#[derive(Clone, Copy)]
struct Pools {
    sac: [u32; SLOT_WORDS],
    sac_sources: [u32; SLOT_WORDS],
    /// Sources counted for their own mana ability that sacrifices them: a
    /// `{T}` one still taps the source, so no other leg taps it (CR 118.3).
    own_sac: [u32; SLOT_WORDS],
    tapped: [u32; SLOT_WORDS],
    yard: [u32; SLOT_WORDS],
    /// Hand cards discarded or exiled by a hand leg (CR 118.3).
    hand: [u32; SLOT_WORDS],
    /// Every candidate a leg looked at, also one it could not take, and also in
    /// a dry run ([`Met::saw`]).
    seen: [u32; SLOT_WORDS],
    /// [`Sacked::by`]: unused entries are `(0, 0)`.
    by: [(u16, u16); SACKERS],
}
impl Pools {
    const EMPTY: Self = Self {
        sac: [0; SLOT_WORDS],
        sac_sources: [0; SLOT_WORDS],
        own_sac: [0; SLOT_WORDS],
        tapped: [0; SLOT_WORDS],
        yard: [0; SLOT_WORDS],
        hand: [0; SLOT_WORDS],
        seen: [0; SLOT_WORDS],
        by: [(0, 0); SACKERS],
    };
    fn excluded(&self, lost: Option<&Lost>, skip: Skip<'_>, kind: u8, slot: u16, c: u16) -> bool {
        let skipped = skip.is_some_and(|s| s.skipped(c));
        match kind {
            leg::SACRIFICE | leg::SACRIFICE_OTHER => {
                bit(&self.sac, c)
                    || skipped
                    || lost.is_some_and(|l| bar::lost_bit(l, 0, c) || bar::lost_bit(l, 1, c))
                    || (bit(&self.sac, slot) && bit(&self.sac_sources, c))
            }
            leg::TAP_UNTAPPED => {
                bit(&self.tapped, c) || skipped || lost.is_some_and(|l| bar::lost_bit(l, 1, c))
            }
            spell_legs::EXILE_FROM_GRAVEYARD => {
                bit(&self.yard, c) || skipped || lost.is_some_and(|l| bar::lost_bit(l, 0, c))
            }
            k if is_hand_leg(k) => bit(&self.hand, c) || skipped,
            _ => false,
        }
    }
    fn mark(&mut self, kind: u8, cand: u16, source: u16) {
        match kind {
            leg::SACRIFICE | leg::SACRIFICE_OTHER => {
                set_bit(&mut self.sac, cand);
                set_bit(&mut self.sac_sources, source);
            }
            leg::TAP_UNTAPPED => set_bit(&mut self.tapped, cand),
            spell_legs::EXILE_FROM_GRAVEYARD => set_bit(&mut self.yard, cand),
            k if is_hand_leg(k) => set_bit(&mut self.hand, cand),
            _ => {}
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

/// How many activations of `ab` the walk counts, and its life cost; `one`
/// when `ab` is its source's only ability of those costs (so its one unit is
/// all it adds, [`LifeBudget::counts`]).
fn pool_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (ab, one): (&Ability<'_>, bool),
    life: &mut LifeBudget,
) -> (u16, u32) {
    let lim = if costs::removes_self(ab) || ab.costs.iter().any(|l| is_per_ab_leg(l.kind)) {
        1
    } else {
        u16::MAX
    };
    let lc = life_cost(ab);
    let cap = match lc {
        0 => lim,
        _ if one && !life.counts(cx, seat, ab) => 0,
        // As many payments as the life left covers (CR 119.4), at most as
        // many as a coupled source repeats: no total asks for more.
        c if life.fits(cx, seat, c) => {
            life.got(c, life.rem() / c);
            u16::try_from(life.rem() / c)
                .unwrap_or(lim)
                .min(lim.min(u16::from(crate::mana::coupled::REPEAT - 1)))
        }
        _ => 0,
    };
    (cap, lc)
}

/// Evaluates and emits `!tap` pool-legged and counter-removing mana abilities in `mask`.
#[cold]
pub(super) fn emit_pools<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, Option<(u16, u8)>),
    (mut mask, lost): (u64, Option<&Lost>),
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<bool, StepError> {
    let (prog, mut chosen, mut any, mut spent) = (cx.env.derive.prog, None, false, 0u32);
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
                let src = (
                    *chosen.get_or_insert_with(|| chosen_ty(cx, slot)),
                    crate::mana::slot_is_snow(&*cx.d, slot),
                );
                if n == 2 {
                    alt.note(cx, seat, Some(slot), &ab0, src);
                }
                alt.note(cx, seat, Some(slot), &ab, src);
            }
        }
        let (mut cap, lc) = pool_cap(cx, seat, (&ab0, n == 1), &mut budget.life);
        let (ctr_cap, per) = costs::remove_reps(cx, slot, &ab0, spent);
        cap = cap.min(ctr_cap);
        let who = (seat, slot);
        let reps = if has_pool_leg(&ab0) {
            budget.claim(cx, who, (&ab0, lost), (cap, true))?
        } else {
            budget.legs_touched = true;
            cap
        };
        spent = spent.saturating_add(u32::from(reps).saturating_mul(per));
        budget.life.charge(u32::from(reps).saturating_mul(lc));
        any |= reps > 0;
        for _ in 0..reps {
            emit_pool_unit(cx, who, (&ab0, n, &alt, chosen), s);
        }
    }
    Ok(any)
}

/// Whether `cand` already contributes a `{T}` mana ability to `Supply` (CR 118.10).
/// One that also sacrifices `cand` contributes unless another leg sacrificed
/// `cand` first (CR 118.3, 601.2h).
fn is_counted_tap_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cand: u16,
    lost: Option<&Lost>,
    pools: &Pools,
) -> Result<bool, StepError> {
    let m = act_sets::masks(&cx.d.view(), usize::from(cand));
    let mut want = if m[1] != act_sets::OVERFLOW || !act_sets::is_overflow(m) {
        u64::from(m[1] & m[2])
    } else {
        decode_overflow_slot(cx, cand, true, false)
    };
    if want == 0 || !pay::can_tap(cx, cand) {
        return Ok(false);
    }
    let prog = cx.env.derive.prog;
    let at = plain::face_of(cx.g, &*cx.d, prog, cand);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, cand, i) else {
            break;
        };
        if !ab.mana
            || !ab.tap
            || lost_ab(lost, cand, &ab)
            || has_tap_leg(&ab)
            || (costs::removes_self(&ab)
                && bit(&pools.sac, cand)
                && (!bit(&pools.own_sac, cand)
                    || gx_state::mutant::on("tap-sac-source-also-helps")))
        {
            continue;
        }
        if super::coupled::shaped(&ab)
            || (super::free(&ab) && try_ready(cx, seat, cand, &ab, true)?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn has_leg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: Option<u16>,
    tap_only: bool,
) -> Result<bool, StepError> {
    let mut has = false;
    super::walk(cx, seat, true, true, |cx, slot, mut want| {
        if skip == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, i) else {
                break;
            };
            let hit = ab.mana
                && super::free(&ab)
                && ab.costs.iter().any(|l| {
                    l.kind == leg::TAP_UNTAPPED
                        || (!tap_only && l.kind == spell_legs::EXILE_FROM_GRAVEYARD)
                });
            if hit {
                has = true;
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    Ok(has)
}

/// Whether `seat` controls any mana source with a `leg::TAP_UNTAPPED` mana ability.
#[cold]
pub(crate) fn has_tap_pool<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    has_leg(cx, seat, None, true)
}

/// `(tapped, yard)` slot bitsets claimed by pool-legged mana abilities.
pub(crate) type ClaimedPools = ([u32; SLOT_WORDS], [u32; SLOT_WORDS]);

/// Battlefield slots tapped and graveyard cards exiled by pool-legged mana
/// abilities (excluding `skip`), preventing delve / convoke double-counting (CR 118.10).
#[cold]
pub(crate) fn claimed_pools<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: Option<u16>,
) -> Result<Option<ClaimedPools>, StepError> {
    if !has_leg(cx, seat, skip, false)? {
        return Ok(None);
    }
    let mut budget = Budget::with_skip(0, &skip, None);
    let mut s = Supply::of([0; unit::CELLS]);
    super::walk(cx, seat, true, true, |cx, slot, want| {
        if skip != Some(slot) {
            super::slot::source_with_want(cx, seat, slot, want, None, &mut budget, &mut s)?;
        }
        Ok(true)
    })?;
    Ok(budget.pools.map(|p| (p.tapped, p.yard)))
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
fn clear_bit(set: &mut [u32; SLOT_WORDS], slot: u16) {
    if let Some(w) = set.get_mut(usize::from(slot) / 32) {
        *w &= !(1 << (slot % 32));
    }
}

fn claim_leg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, outer): (u8, u16, Option<u16>),
    (ab, l, skip, lost): (&Ability<'_>, &Leg, Skip<'_>, Option<&Lost>),
    (cap, keep): (u16, bool),
    pools: &mut Pools,
) -> Result<u16, StepError> {
    let who: costs::Who = (
        seat,
        slot,
        costs::removes_self(ab),
        outer,
        ab.tap.then_some(slot),
    );
    let (mut cands, mut total) = ([0u32; SLOT_WORDS], 0u16);
    // A dry run asks only how often the leg can be paid, so `cap * l.n` is
    // enough. For `TAP_UNTAPPED`, non-mana candidates are never struck off
    // below, so `need` of them ends a dry run early too.
    // A hand leg keeps one card back (below), so it needs one more.
    let need = cap
        .saturating_mul(l.n)
        .saturating_add(u16::from(is_hand_leg(l.kind)));
    let dry_tap = !keep && l.kind == leg::TAP_UNTAPPED;
    let enough = if keep || dry_tap { u16::MAX } else { need };
    let mana_bits = if dry_tap {
        convert::all_mana_bits(&cx.d.view(), cx.g.regions().n)
    } else {
        [0u32; SLOT_WORDS]
    };
    let mut safe = 0u16;
    costs::each_unordered(cx, l, who, |cand| {
        set_bit(&mut pools.seen, cand);
        if !pools.excluded(lost, skip, l.kind, slot, cand) {
            set_bit(&mut cands, cand);
            total = total.saturating_add(1);
            if dry_tap && !bit(&mana_bits, cand) {
                safe = safe.saturating_add(1);
                if safe >= need {
                    return false;
                }
            }
        }
        total < enough
    });
    if dry_tap && safe >= need {
        return Ok(cap);
    }
    if l.kind == leg::TAP_UNTAPPED && total != 0 {
        let raw = cands;
        for c in bits(&raw) {
            if act_sets::has_mana(&cx.d.view(), usize::from(c))
                && is_counted_tap_source(cx, seat, c, lost, pools)?
            {
                clear_bit(&mut cands, c);
                total -= 1;
            }
        }
    }
    // CR 601.2a, 601.2g: one candidate card stays in the hand for the spell
    // being cast (module doc).
    if is_hand_leg(l.kind) {
        total = total.saturating_sub(1);
    }
    let reps = total.checked_div(l.n).unwrap_or(0).min(cap);
    if keep {
        let rem = reps.saturating_mul(l.n);
        mark_taken(cx, (l.kind, slot), (cands, rem, total), pools)?;
    }
    Ok(reps)
}

/// Marks `rem` of `cands` (`total` of them count) taken by `slot`'s leg of
/// `kind`. A sacrifice takes the permanents [`spared`] names last, and notes
/// the taker of each coupled one in [`Pools::by`].
fn mark_taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (kind, slot): (u8, u16),
    (mut cands, rem, total): ([u32; SLOT_WORDS], u16, u16),
    pools: &mut Pools,
) -> Result<(), StepError> {
    if !matches!(kind, leg::SACRIFICE | leg::SACRIFICE_OTHER) {
        convert::mark_claimed(&cx.d.view(), (kind, slot, rem >= total), &cands, rem, pools);
        return Ok(());
    }
    let [coupled, own] = spared(cx, &mut cands)?;
    let (v, mut left) = (cx.d.view(), rem);
    for (k, set) in [cands, coupled, own].iter().enumerate() {
        let (n, before) = (bits(set).count() as u16, pools.sac);
        let take = left.min(n);
        convert::mark_claimed(&v, (kind, slot, take >= n), set, take, pools);
        left -= take;
        let taken = bits(set).filter(|&c| k == 1 && !bit(&before, c) && bit(&pools.sac, c));
        for c in taken {
            if let Some(e) = pools.by.iter_mut().find(|e| **e == (0, 0)) {
                *e = (c, slot);
            }
        }
    }
    Ok(())
}

/// Takes out of `cands` the permanents whose own mana ability sacrifices or, coupled,
/// taps them (`coupled::spare_kind`): those of a coupled ability, then those of a
/// cost-free one, to sacrifice only when no other candidate is left (CR 118.3:
/// a permanent is sacrificed once, so the leg spares the one whose own ability
/// still makes mana; a coupled one it takes is traded for the leg's mana).
#[cold]
fn spared<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
        if let Some(set) = super::coupled::spare_kind(cx, c)?.and_then(|k| out.get_mut(k)) {
            clear_bit(cands, c);
            set_bit(set, c);
        }
    }
    Ok(out)
}
