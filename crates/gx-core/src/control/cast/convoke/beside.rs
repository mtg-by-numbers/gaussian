//! `gx-core::control::cast::convoke::beside`: the tap-pay unit of a source that
//! also has a coupled mana ability (CR 702.51a, 702.126a, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::GENERIC;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::{Ctx, GameStore, StepError, activate};
use crate::mana;

/// The tap-pay unit of `slot` (`allow`) when `slot` also has a coupled mana
/// ability that taps it: the unit is one `Multi` alternative and the ability
/// forfeits it, so one `{T}` pays the spell's cost or the ability, never both
/// (CR 702.51a, 702.126a, 605.3a). `None` when `slot` has no such ability
/// (the caller adds the unit as it does any other); `Some(false)` when the
/// supply had no room, the unit then added as in the `None` case.
fn tap_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    allow: u8,
    supply: &mut mana::Supply,
) -> Result<Option<bool>, StepError> {
    let tap_mask = allow & 0x3f;
    let attr = if allow & (1 << GENERIC) != 0 {
        unit::GENERIC
    } else {
        0
    };
    let (key, mask) = if tap_mask != 0 {
        (mana::coupled::tap_pay_key(attr), tap_mask)
    } else if attr != 0 {
        (mana::coupled::tap_pay_key(0), mana::multi::GEN_ONLY)
    } else {
        return Ok(None);
    };
    let word = mana::coupled::tap_forfeit(if tap_mask != 0 { attr } else { 0 }, mask);
    let mut next = *supply;
    let Some(ok) = activate::tap_exclusive(cx, seat, slot, word, &mut next)? else {
        return Ok(None);
    };
    if ok && next.multi.push_with(&[key], &[1], &[mask]) {
        *supply = next;
        return Ok(Some(true));
    }
    Ok(Some(false))
}

/// Adds `slot`'s tap-pay unit beside its coupled mana ability when `sm` says
/// it has no cost-free mana (see [`tap_pay`]); `true` when it did, `false`
/// when the caller adds the unit as for any other source. A supply with no
/// room counts an approximation.
pub(super) fn merge<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (sm, allow): (&activate::SlotMana, u8),
    supply: &mut mana::Supply,
) -> Result<bool, StepError> {
    if !matches!(sm, activate::SlotMana::None) || supply.coupled.len == 0 {
        return Ok(false);
    }
    let found = tap_pay(cx, seat, slot, allow, supply)?;
    if found == Some(false) {
        cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
    }
    Ok(found == Some(true))
}
