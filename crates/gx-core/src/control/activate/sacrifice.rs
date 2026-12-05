//! `gx-core::control::activate::sacrifice`: the mana abilities that sacrifice
//! their own source, offered and chosen only while the total stays payable
//! (CR 601.2g, 601.2h, 605.3a, 602.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! The potential counts such a source as one unit, so a listing may say a
//! cast is payable only through it. Activating it is irreversible inside the
//! payment (the source is gone), so the window lists an ability of it, and
//! automatic payment picks one, only when the pool, what the ability adds
//! and the potential of every other source still pay the locked total. A
//! flexible source (one ability per colour) therefore offers the colours
//! that pay and no other, and a payment never ends in a dead window.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Afford, Bar, Ctx, GameStore, StepError, ability_of, operand, pay, plain,
    potential::{SlotPot, chosen_ty, free, merge_all},
    try_potential_into_without, try_ready, try_ready_in, walk,
};
use crate::legal::{Sink, class, code};
use crate::mana::{self, Supply};

/// Lazily-built [`SlotPot`] with a one-slot cache so testing all abilities of
/// one flexible sacrificing source computes "supply without `slot`" once in
/// O(1) instead of rescanning the battlefield per candidate (issue #805).
struct SacCache {
    pot: SlotPot,
    built: bool,
    cached: Option<(u16, Supply)>,
    admit: u128,
    tap_pay: Option<(u16, u8)>,
}

impl SacCache {
    const fn new(admit: u128, tap_pay: Option<(u16, u8)>) -> Self {
        Self {
            pot: SlotPot::empty(),
            built: false,
            cached: None,
            admit,
            tap_pay,
        }
    }

    /// Supply without `slot`, computed once per slot from `self.pot` (O(1) for
    /// flex and single-ability fixed sacrificing sources; exact fallback to
    /// `try_potential_into_without` otherwise).
    fn without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        bar: &Bar,
    ) -> Result<Supply, StepError> {
        if let Some((s, sup)) = self.cached
            && s == slot
        {
            return Ok(sup);
        }
        if !self.built {
            self.pot.build(cx, seat, bar)?;
            self.built = true;
        }
        let sup = match self.pot.without_slot(cx, seat, slot, bar.lost.as_ref())? {
            Some(s) => s,
            None => {
                let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
                try_potential_into_without(
                    cx,
                    seat,
                    ([Some(slot), bar.reserved()], bar.lost.as_ref()),
                    &mut s,
                )?;
                s
            }
        };
        self.cached = Some((slot, sup));
        Ok(sup)
    }

    fn keeps_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        bar: &Bar,
        ab: &gx_prog::spell::Ability<'_>,
        total: &[u8; 8],
    ) -> Result<bool, StepError> {
        if !super::costs::sacrifices_self(ab) {
            return Ok(true);
        }
        let mut s = self.without(cx, seat, slot, bar)?;
        let chosen = chosen_ty(cx, slot);
        merge_all(cx, &mut s.cells, ab, seat, chosen);
        if mana::pays(&s, total, self.admit) {
            return Ok(true);
        }
        let Some(cf) = self.tap_pay else {
            return Ok(false);
        };
        let gen_only = crate::control::cast::convoke::units_without(
            cx,
            cf,
            (seat, self.admit),
            Some(slot),
            &mut s,
        )?;
        let mut t = *total;
        if let Some(g) = t.get_mut(gx_prog::spell::GENERIC) {
            *g = g.saturating_sub(gen_only);
        }
        Ok(mana::pays(&s, &t, self.admit))
    }
}

/// [`super::list_paying_bar`] for a window whose locked total is
/// `total`: a sacrificing mana ability is listed only when it
/// keeps `total` payable (or the pool already pays).
pub fn list_paying_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    admit: u128,
    sink: &mut Sink,
) {
    let _ = try_list_paying_for(cx, seat, bar, total, admit, sink);
}

/// Fallible [`list_paying_for`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_list_paying_for<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    admit: u128,
    sink: &mut Sink,
) -> Result<(), StepError> {
    try_list_paying_for_tap_pay(cx, seat, bar, total, (admit, None), sink)
}

/// Like [`try_list_paying_for`], accounting for tap-pay (convoke/improvise)
/// permanents other than the sacrificed source when `tap_pay` names a
/// `TAP_PAY` face (CR 702.51a, 702.126a).
pub(crate) fn try_list_paying_for_tap_pay<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    (admit, tap_pay): (u128, Option<(u16, u8)>),
    sink: &mut Sink,
) -> Result<(), StepError> {
    let pooled = mana::plan(&mana::pool(cx.g, seat), total, admit).is_some();
    let mut af = Afford::new();
    let mut cache = SacCache::new(admit, tap_pay);
    let mut memo = plain::Memo::new();
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        // `ability_of` is `face_of` then `prog.ability`; the face is read once.
        let Some((card, face)) = plain::face_of(cx.g, &*cx.d, prog, slot) else {
            return Ok(true);
        };
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let key = plain::key(card, face, i);
            // A plain ability (see `plain`), decoded now or before: ready is
            // `{T}`, `bars` is `bars_plain`, and with no leg it sacrifices
            // nothing, so `keeps_payable` is true.
            if memo.get(key).is_none() {
                let Some(ab) = prog.ability(card, face, i) else {
                    break;
                };
                if !plain::is_plain(prog, &ab) {
                    if ab.mana
                        && !bar.bars(slot, &ab)
                        && try_ready_in(cx, seat, slot, &ab, true, &mut af)?
                        && (pooled || cache.keeps_payable(cx, seat, slot, &bar, &ab, total)?)
                        && !sink.push(code(class::MANA, operand(slot, i)))
                    {
                        return Ok(false);
                    }
                    continue;
                }
                memo.note(key, 0);
            }
            if !bar.bars_plain(slot)
                && pay::can_tap(cx, slot)
                && !sink.push(code(class::MANA, operand(slot, i)))
            {
                return Ok(false);
            }
        }
        Ok(true)
    })
}

/// Automatic payment's last resort, once the mechanical sources cannot pay
/// alone (a player keeps the artifact when lands suffice): a self-sacrificing
/// mana ability with constant `ADD_MANA` ops only (the op check of
/// `autopay::mechanical`), lowest slot and index first. One that makes the
/// total payable with the pool and the sources that sacrifice nothing wins;
/// else the first that keeps `total` payable and adds a type the remaining cost
/// needs. A source is never spent for a type the plan does not need.
pub fn first_sacrificing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    admit: u128,
) -> Option<(u16, u8)> {
    try_first_sacrificing(cx, seat, bar, total, admit)
        .ok()
        .flatten()
}

/// Fallible [`first_sacrificing`]: propagates view-pool capacity stalls (D5).
pub(crate) fn try_first_sacrificing<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    admit: u128,
) -> Result<Option<(u16, u8)>, StepError> {
    let pool = mana::pool(cx.g, seat);
    // Every source's sacrificing abilities, no `{T}` ones.
    let mut all = [0u32; 2 * super::SLOT_WORDS];
    all[..super::SLOT_WORDS].fill(u32::MAX);
    let mut base = Supply::of([0; gx_state::event::mana::CELLS]);
    try_potential_into_without(cx, seat, ([bar.reserved(), None], Some(&all)), &mut base)?;
    let mut cache = SacCache::new(admit, None);
    let (mut closes, mut needed) = (None, None);
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            let mask = crate::control::cast::autopay::pure_ops_admit(&ab, admit);
            if !(ab.mana
                && super::costs::sacrifices_self(&ab)
                && free(&ab)
                && mask != 0
                && !bar.bars(slot, &ab)
                && try_ready(cx, seat, slot, &ab, true)?)
            {
                continue;
            }
            let kept = base.cells;
            let chosen = chosen_ty(cx, slot);
            merge_all(cx, &mut base.cells, &ab, seat, chosen);
            let pays = mana::pays(&base, total, admit);
            base.cells = kept;
            if pays {
                closes = Some((slot, i));
                return Ok(false);
            }
            if needed.is_none()
                && crate::control::cast::autopay::useful(&pool, total, mask, admit)
                && cache.keeps_payable(cx, seat, slot, &bar, &ab, total)?
            {
                needed = Some((slot, i));
            }
        }
        Ok(true)
    })?;
    Ok(closes.or(needed))
}
