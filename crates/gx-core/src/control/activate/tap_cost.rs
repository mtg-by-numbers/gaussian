//! `gx-core::control::activate::tap_cost`: the permanents an activation's tap
//! cost still takes while its mana is paid (CR 602.2b, 601.2g, 601.2h, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! The mana comes first (CR 601.2g), so an untapped permanent the cost's
//! [`leg::TAP_UNTAPPED`] takes must still be untapped once the mana is made.
//! Which of the candidates stay is open while there are more than the leg takes:
//! any may be tapped for mana, as long as enough are left. Automatic payment asks
//! it of a whole plan ([`TapCost::spare`]) or of one step ([`TapCost::leaves`]).

pub(super) mod another;
mod due;
pub(super) mod given;
mod more;
pub(super) mod pairing;
pub(super) mod pick;

use gx_prog::spell::{Ability, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::limit::{self, Limit};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::ViewId;

use super::super::cast::costs::{GUARD_MAX, TAP_SET_MAX, some_set};
use super::afford::kept::{SETS_MAX, sets};
use super::potential::has_pool_leg_source;
use super::{
    Bar, Ctx, FrameRef, GameStore, SLOT_WORDS, StepError, ability_of, bits, costs, sacrifice,
    try_controlled,
};
use crate::cost::WidePips;

/// The untapped permanents an activation's tap leg can take, and how many it takes.
pub(crate) struct TapCost {
    cands: [u32; SLOT_WORDS],
    n: u32,
}

/// The cost legs that tap or sacrifice other permanents.
const TAKES: [u8; 3] = [leg::TAP_UNTAPPED, leg::SACRIFICE, leg::SACRIFICE_OTHER];

/// Whether the cost of `ab` taps or sacrifices other permanents.
pub(super) fn takes_others(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| TAKES.contains(&l.kind))
}

/// Whether every mana ability of the permanent in `slot` taps or sacrifices other permanents
/// as a cost and is short of them once `gone` has left (CR 118.3): it makes no mana then.
pub(crate) fn needs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    gone: u16,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    let (prog, mut left) = (cx.env.derive.prog, super::mana_mask(cx, slot)?);
    while left != 0 {
        let i = left.trailing_zeros() as u8;
        left &= left - 1;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
            return Ok(false);
        };
        let own = ab.tap.then_some(slot);
        let who = (seat, slot, costs::removes_self(&ab), None, own);
        let short = ab.costs.iter().any(|l| {
            let mut have = 0u16;
            TAKES.contains(&l.kind) && {
                costs::each_unordered(cx, l, who, |c| {
                    have += u16::from(c != gone);
                    have < l.n
                });
                have < l.n
            }
        });
        if !short {
            return Ok(false);
        }
    }
    Ok(true)
}

impl TapCost {
    /// The tap leg of the `Activate` frame `f`, `None` when its cost has none. A
    /// cost with two of them is `None` too: no card of the release has one with a
    /// mana cost, and a total power (CR 702.122a) comes with no mana to pay.
    pub(crate) fn of_frame<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        seat: u8,
    ) -> Result<Option<Self>, StepError> {
        if gx_state::mutant::on("autopay-taps-what-the-tap-cost-needs") {
            return Ok(None);
        }
        Self::due(cx, f, seat)
    }

    /// [`Self::of_frame`], for the window.
    pub(crate) fn due<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        seat: u8,
    ) -> Result<Option<Self>, StepError> {
        let Some(ab) = super::frame_ability(cx, f) else {
            return Ok(None);
        };
        if ab.costs.is_empty() {
            return Ok(None);
        }
        let src = ObjRef::from_u32(cx.read(f.at as usize + super::OBJ, 4) as u32).slot;
        super::xcost::at_costs(cx, f, &ab, move |cx, ab| Self::of(cx, (seat, src), ab))
    }

    /// The tap leg of `ab`, an ability of the permanent in `src` ([`Self::of_frame`]).
    pub(in crate::control) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, src): (u8, u16),
        ab: &Ability<'_>,
    ) -> Result<Option<Self>, StepError> {
        let mut legs = ab.costs.iter().filter(|l| l.kind == leg::TAP_UNTAPPED);
        let (Some(l), None) = (legs.next(), legs.next()) else {
            return Ok(None);
        };
        cx.pull(ViewId::Chars)?;
        // CR 107.5: the ability's own `{T}` taps the source, no candidate then.
        let no_me = costs::spent(cx, (seat, src), ab) || ab.tap;
        let who = (seat, src, no_me, None, None);
        let mut cands = [0u32; SLOT_WORDS];
        costs::each_unordered(cx, l, who, |c| {
            if let Some(w) = cands.get_mut(usize::from(c) / 32) {
                *w |= 1 << (c % 32);
            }
            true
        });
        let n = u32::from(l.n);
        Ok(Some(Self { cands, n }))
    }

    /// The tap leg of mana ability `i` of the permanent in `slot`.
    pub(crate) fn of_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        (slot, i): (u16, u8),
    ) -> Result<Option<Self>, StepError> {
        let prog = cx.env.derive.prog;
        match ability_of(cx.g, &*cx.d, prog, slot, i) {
            Some(ab) => Self::of(cx, (seat, slot), &ab),
            None => Ok(None),
        }
    }

    /// Whether the permanent in `slot` can pay the leg.
    pub(crate) fn takes(&self, slot: u16) -> bool {
        (self.cands.get(usize::from(slot) / 32)).is_some_and(|w| w >> (slot % 32) & 1 != 0)
    }

    /// How many of the candidates the mana may tap.
    pub(crate) fn spare(&self) -> u32 {
        let have: u32 = self.cands.iter().map(|w| w.count_ones()).sum();
        have.saturating_sub(self.n)
    }

    /// Whether `total` and the leg can both still be paid once ability `i` of the
    /// permanent in `slot` is activated: some set of candidates as large as the
    /// leg, kept out of every other mana ability, leaves the pool, what the
    /// ability adds and the other sources enough (CR 601.2g, 601.2h). A
    /// candidate no mana ability can take is kept for nothing. Past
    /// [`SETS_MAX`] sets the answer is no.
    pub(crate) fn leaves<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        (slot, i): (u16, u8),
        (total, admit): (&WidePips, u128),
        bar: &Bar,
    ) -> Result<bool, StepError> {
        let prog = cx.env.derive.prog;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
            return Ok(false);
        };
        let spent = ab.tap || costs::removes_self(&ab);
        let sources = try_controlled(cx, seat, true)?;
        // A mana ability that taps or gives up another permanent can take any.
        let any = has_pool_leg_source(cx, seat)?;
        let (mut held, mut k, mut free) = ([0u16; GUARD_MAX], 0usize, 0usize);
        for c in bits(&self.cands).filter(|&c| !(spent && c == slot)) {
            let source = (sources.get(usize::from(c) / 32)).is_some_and(|w| w >> (c % 32) & 1 != 0);
            if !source && !any {
                free += 1;
            } else if let Some(x) = held.get_mut(k) {
                *x = c;
                k += 1;
            } else {
                return Ok(false);
            }
        }
        let need = (self.n as usize).saturating_sub(free);
        let mut keeps = |set: &mut dyn Iterator<Item = u16>| {
            let mut kept = [0u32; SLOT_WORDS];
            for c in set {
                if let Some(w) = kept.get_mut(usize::from(c) / 32) {
                    *w |= 1 << (c % 32);
                }
            }
            sacrifice::try_keeps(
                cx,
                seat,
                &bar.only_keeping(&kept),
                (slot, &ab),
                (total, admit),
            )
        };
        let held = held.get(..k).unwrap_or(&[]);
        if k < need || !keeps(&mut core::iter::empty())? {
            return Ok(false);
        }
        if need == 0 || keeps(&mut held.iter().copied())? {
            return Ok(true);
        }
        if k == need || limit::over(Limit::Sets, need > TAP_SET_MAX || sets(k, need) > SETS_MAX) {
            return Ok(false);
        }
        some_set(held, None, need, &mut |set| {
            keeps(&mut set.into_iter().flatten())
        })
    }
}
