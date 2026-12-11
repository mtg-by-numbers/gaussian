//! `gx-core::control::activate::potential::coupled`: the mana abilities whose
//! cost includes mana, read into a seat's supply (CR 605.1a, 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! The walks count only cost-free mana abilities ([`free`]); one whose cost
//! has mana is a conversion of other mana, not a unit (`mana::coupled`).
//! A walk tracks per slot whether it met such an ability ([`free_or_mark`],
//! and `slot::has_legged_free` past a ready cost-free one) and sets the
//! environment flag ([`note`]) when the source can pay `{T}`, so a board with
//! no coupled source pays no second walk; then [`fill`] walks the mana
//! sources once more and pushes each source with a ready `{T}` ability of that
//! shape (mana and `{T}` alone, constant words) into `s.coupled`. A source
//! that also has a ready cost-free mana ability adds that ability's mana to
//! the cells as before, and its entry carries that word: activating the entry
//! takes it out first (one `{T}`, CR 605.3a), so the source is never counted
//! twice. A source whose cost-free side is more than one ready constant word
//! with no cost leg is counted by that side alone.

use gx_prog::spell::{Ability, Timing};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{class, costs, flex, hand, identity, pay};
use super::{
    Ctx, GameStore, SkipSlots, StepError, ability_of, chosen_ty, free, is_flow_op, lost_ab,
    try_ready, walk, yield_chosen,
};
use crate::mana::{COUPLED_WORDS, Supply};

/// Whether `ab` has the coupled shape: a `{T}` mana ability with a mana
/// cost and no cost part past mana and `{T}`.
#[inline]
pub(super) fn shaped(ab: &Ability<'_>) -> bool {
    ab.mana && ab.tap && ab.cost != [0; 8] && ab.costs.is_empty()
}

/// [`free`], recording in `seen` when `ab` has the coupled shape ([`shaped`])
/// so the caller can [`note`] the slot if its own walk ends without a ready
/// cost-free mana ability.
#[inline]
pub(super) fn free_or_mark(ab: &Ability<'_>, seen: &mut bool) -> bool {
    if free(ab) {
        return true;
    }
    if !*seen && shaped(ab) {
        *seen = true;
    }
    false
}

/// Notes `slot` in the environment when `seen` (its walk met a coupled-shaped
/// mana ability) and `slot` can pay `{T}`: [`fill`] pushes no other
/// ([`ready_unpaid`] ends with the same test), so a board whose coupled
/// sources are tapped or summoning sick keeps the cells-only walk and pays
/// no second one.
#[inline]
pub(super) fn note<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    seen: bool,
) {
    if seen && !cx.env.coupled_seen && pay::can_tap(cx, slot) {
        cx.env.coupled_seen = true;
    }
}

/// Starts a walk's note: clears the flag, returning what it held (a walk
/// inside a walk, through `try_ready`, keeps the outer walk's note).
#[inline]
pub(super) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    core::mem::replace(&mut cx.env.coupled_seen, false)
}

/// Ends a walk's note: whether the walk met a coupled ability, restoring
/// the flag [`begin`] returned.
#[inline]
pub(super) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prev: bool,
) -> bool {
    core::mem::replace(&mut cx.env.coupled_seen, prev)
}

/// Pushes `seat`'s coupled sources into `s.coupled` (one walk of its mana
/// sources, less `skip` and what `lost` bars). A source with one ready
/// cost-free mana ability of one constant word and no cost leg is pushed
/// with that word to forfeit (the walks merged it into the cells); one with
/// any other ready cost-free side is left to the walk that counted it; one
/// past `mana::COUPLED` entries is left out and counted in `env.mana_approx`.
pub(super) fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, S: SkipSlots>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (skip, lost): (S, Option<&super::super::bar::Lost>),
    s: &mut Supply,
) -> Result<(), StepError> {
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if skip.skipped(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        let (mut found, mut frees) = (None, 0u64);
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if !ab.mana || lost_ab(lost, slot, &ab) {
                continue;
            }
            if free(&ab) {
                frees |= 1 << i;
                continue;
            }
            if found.is_none()
                && shaped(&ab)
                && ready_unpaid(cx, seat, slot, &ab)
                && let Some(words) = const_words(&ab, chosen_ty(cx, slot))
            {
                found = Some((ab.cost, words));
            }
        }
        let Some((cost, words)) = found else {
            return Ok(true);
        };
        let Some(free) = free_word(cx, seat, slot, frees)? else {
            return Ok(true);
        };
        if !s.coupled.push_with_free(cost, words, free) {
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
        Ok(true)
    })
}

/// What the walks merged into the cells for `slot`'s ready cost-free mana
/// abilities among `frees` (ability bits): `Some(0)` for none, `Some(w)` for
/// one ready ability with no cost leg adding the one constant word `w`, and
/// `None` for any other shape (the walks counted it some other way).
fn free_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    mut frees: u64,
) -> Result<Option<u32>, StepError> {
    let prog = cx.env.derive.prog;
    let mut out = Some(0);
    while frees != 0 {
        let i = frees.trailing_zeros() as u8;
        frees &= frees - 1;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
            break;
        };
        if !try_ready(cx, seat, slot, &ab, true)? {
            continue;
        }
        if out != Some(0) || !ab.costs.is_empty() {
            return Ok(None);
        }
        out = match const_words(&ab, chosen_ty(cx, slot)) {
            Some([w, 0]) => Some(w),
            _ => return Ok(None),
        };
    }
    Ok(out)
}

/// Up to [`COUPLED_WORDS`] unbranched constant `ADD_MANA` words of `ab`
/// (merging equal keys), or `None` for branched/non-constant/overflow yields.
fn const_words(ab: &Ability<'_>, chosen: u8) -> Option<[u32; COUPLED_WORDS]> {
    let (mut out, mut len) = ([0u32; COUPLED_WORDS], 0usize);
    for &op in ab.effect.ops {
        if let Some(w) = yield_chosen(op, ab.effect.consts, chosen) {
            let (k, n) = (unit::key_of(w), ((w >> 16) & 0xff) as u8);
            if n == 0 || usize::from(unit::ty(k)) >= unit::TYPES {
                return None;
            }
            if let Some(s) = out
                .get_mut(..len)
                .and_then(|sl| sl.iter_mut().find(|&&mut c| unit::key_of(c) == k))
            {
                *s = unit::word(k, (((*s >> 16) & 0xff) as u8).checked_add(n)?);
            } else {
                *out.get_mut(len)? = unit::word(k, n);
                len += 1;
            }
        } else if is_flow_op(&op) || op.is(gx_prog::op::Opcode::AddMana) {
            return None;
        }
    }
    (len > 0).then_some(out)
}

/// `try_ready` for a coupled ability less its mana cost, which the supply's
/// search pays (`mana::coupled::pays`): a mana ability with instant timing
/// and no target, ready by class, identity and zone, whose source can pay
/// `{T}` (CR 602.5a, 302.6). Never asks the potential, so a walk inside it
/// does not recur.
fn ready_unpaid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    if costs::instant_only(ab)
        || flex::any(ab)
        || !ab.effect.targets.is_empty()
        || ab.effect.timing != Timing::Instant
        || !class::ready(cx, seat, slot, ab.effect.routine)
        || !identity::identity_ok(cx.g, seat, ab.identity)
    {
        return false;
    }
    let r = cx.g.regions();
    let Some(st) = r.slots.get(usize::from(slot)) else {
        return false;
    };
    hand::zone_ok(ab.zone, st.zone, gx_state::zone::battlefield(r.n)) && pay::can_tap(cx, slot)
}

#[cfg(test)]
mod tests;
