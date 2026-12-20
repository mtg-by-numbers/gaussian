//! `gx-core::control::activate::potential::coupled::exclusive`: which coupled
//! mana abilities of a convoke or improvise candidate exclude its tap-pay unit
//! (CR 601.2g, 601.2h, 605.3a, 702.51a, 702.126a).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Mana abilities are activated before the total cost is paid, and a convoke
//! or improvise tap is part of paying it. An ability that taps its source uses
//! the one `{T}` the tap-pay unit needs; one that sacrifices it (with no `{T}`)
//! leaves nothing to tap afterwards. Either way the source pays the ability or
//! the spell, never both (#6407). An ability that does neither leaves the unit
//! beside it: its mana comes first, the tap after ([`keeps_unit`]).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::{costs, plain, walk};
use super::super::{Ctx, GameStore, StepError, free, legs};

/// The word a coupled ability forfeits. A tap-pay read (`tap`) keeps the
/// abilities that tap or sacrifice their source (`gives_up`) and add no
/// cost-free word, each forfeiting `tap`; any other read keeps them all with
/// their own word.
pub(super) fn tap_word(tap: Option<u32>, (taps, sacs, free): (bool, bool, u32)) -> Option<u32> {
    // Engine point (CR 601.2g, 601.2h): an ability that sacrifices its source
    // without `{T}` is counted beside that source's tap-pay unit.
    let gives_up = taps || (sacs && !gx_state::mutant::on("tap-pay-beside-own-sacrifice"));
    match tap {
        None => Some(free),
        Some(t) if gives_up && free == 0 => Some(t),
        Some(_) => None,
    }
}

/// Whether every cost-free mana ability of `slot` leaves it untapped and in
/// place (no `{T}`, no self-removal, no leg taking a shared object), with one
/// at least: then its mana and its tap-pay unit both count (activate first,
/// tap after, CR 601.2g, 601.2h, 702.51a, 702.126a), never one or the other.
pub(crate) fn keeps_unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<bool, StepError> {
    // Engine point (CR 601.2g, 702.51a): such a source's mana and its tap-pay
    // unit are counted as one alternative.
    if gx_state::mutant::on("tap-pay-either-or-untapped-mana") {
        return Ok(false);
    }
    let (prog, mut want) = (cx.env.derive.prog, walk::mana_mask(cx, slot)?);
    let at = plain::face_of(cx.g, &*cx.d, prog, slot);
    let mut any = false;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, i) else {
            break;
        };
        if !ab.mana || !free(&ab) {
            continue;
        }
        if ab.tap || costs::removes_self(&ab) || legs::has_pool_leg(&ab) {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}
