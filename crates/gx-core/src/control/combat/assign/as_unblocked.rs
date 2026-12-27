//! `gx-core::control::combat::assign::as_unblocked`: "you may have this creature assign its combat
//! damage as though it weren't blocked" (CR 510.1c, 609.4), one question before the amounts of a
//! blocked attacker.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Damage assignment".
//!
//! The answer waits in the attacker's own amount of the damage frame, which only the planeswalker's
//! share uses besides (CR 702.19c), and that is asked after it: once a share is there, the answer
//! was no exactly when a live blocker has an amount.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d10_combat::Combatant;

use super::super::{Unit, checks, damage, n_pairs};
use super::{Ask, blocker, chosen};
use crate::control::{Ctx, GameStore};

/// The attacker's amount word while the answer is no, and yes.
const NO: u32 = 0xFFFE;
const YES: u32 = NO + 1;

/// The amount word of answer `n` (1 yes, 0 no).
pub(super) const fn word(n: u32) -> u32 {
    if n == 0 { NO } else { YES }
}

/// The planeswalker's share in slot `slot`, if it is chosen: an answer there is none.
pub(super) fn walker_amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    slot: usize,
) -> Option<u32> {
    chosen(cx, at, slot).filter(|&v| v + 1 < NO)
}

/// Whether blocked attacker `u` (row `i`, `c`) assigns its damage as though it weren't blocked, or
/// the open question. Nothing is read in a game whose program has no such rule.
#[inline]
pub(super) fn settled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    row: (usize, &Combatant),
    u: &Unit,
) -> Result<bool, Ask> {
    if !cx.env.derive.prog.has_as_unblocked() {
        return Ok(false);
    }
    slow(cx, at, row, u)
}

#[cold]
#[inline(never)]
fn slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    (i, c): (usize, &Combatant),
    u: &Unit,
) -> Result<bool, Ask> {
    match checks::Active::collect(cx).assigns_as_unblocked(cx, u) {
        None => return Ok(false),
        Some(false) => return Ok(true),
        Some(true) => {}
    }
    let pairs = n_pairs(cx.g);
    let slot = pairs + i;
    match chosen(cx, at, slot).map(|v| v + 1) {
        Some(NO) => Ok(false),
        Some(YES) => Ok(true),
        Some(_) => Ok(!(0..pairs)
            .any(|p| damage::pair_blocker(cx, p, i).is_some() && chosen(cx, at, p).is_some())),
        // Engine point (CR 609.4): wrong, the controller has no choice, and it always does.
        None if gx_state::mutant::on("as-unblocked-is-forced") => Ok(true),
        None => Err(Ask {
            slot,
            row: i,
            walker: false,
            blocker: false,
            as_unblocked: true,
            lo: 0,
            hi: 1,
            default: u32::from(damage::recipient(cx, c.target).is_some()),
            // CR 702.22j: the defending player while a creature with banding blocks it, since this
            // is part of how its damage is assigned.
            seat: blocker::attacker_assigner(cx, i, u.controller),
        }),
    }
}
