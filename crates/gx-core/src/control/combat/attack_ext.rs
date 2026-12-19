//! Attack declaration rules beyond `rule::may_attack` (cr2-seams stub;
//! owner: the combat lane, CR 508.1d to 508.1h requirements, restrictions
//! and costs, 802 to 806 multiplayer attack options). [`extra`] is called
//! once per candidate attacker, from the one predicate the legal list and
//! the answer check share, so a rule written here holds for both.

use super::{Ctx, GameStore, Unit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// Whether creature `u`, which `seat` controls, may be declared an
/// attacker beyond the printed rules (CR 508.1): true yet.
#[inline]
pub(super) fn extra<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
) -> bool {
    let _ = (cx, u, seat);
    true
}

/// Engine points (CR 806.2b, 903.2): attack left (only the next seat is
/// attacked); a range of influence of one (only the seats beside the attacker).
#[inline(always)]
pub(super) fn wrong_range(from: u8, s: u8, n: usize) -> bool {
    let (from, s, n) = (usize::from(from), usize::from(s), n.max(1));
    let left = (from + 1) % n == s;
    (gx_state::mutant::on("ffa-attacks-left-only") && !left)
        || (gx_state::mutant::on("commander-range-of-influence-one")
            && !left
            && (s + 1) % n != from)
}
