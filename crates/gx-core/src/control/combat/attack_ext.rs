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

/// The player a creature `seat` declares attacks at player `t` attacks, as
/// `(target, defending seat)`: `t` itself (CR 506.2, 802.1, 806.2). Engine
/// points, each wrong branch reading its operands only when on.
pub(super) fn declared_seat(seat: u8, t: u32, n: usize) -> (u32, u8) {
    let t = wrong_seat(u32::from(seat), t, n as u32).unwrap_or(t);
    (t, t as u8)
}

fn wrong_seat(me: u32, t: u32, n: u32) -> Option<u32> {
    // Engine point (CR 802.1, 806.2): wrong, every creature attacks the next seat.
    if gx_state::mutant::on("attack-single-defender") {
        return Some((me + 1) % n);
    }
    // Engine point (CR 806.2a): wrong, only the seats beside the attacker
    // may be attacked; another is read as the next seat.
    if gx_state::mutant::on("attack-neighbours-only") && t != (me + 1) % n && t != (me + n - 1) % n
    {
        return Some((me + 1) % n);
    }
    // Engine point (CR 802.2a, 802.4a): wrong, the attack goes to the next
    // opponent after the one chosen.
    if gx_state::mutant::on("attack-shifted") {
        return (1..n).map(|k| (t + k) % n).find(|&x| x != me);
    }
    // Engine point (CR 806.1, 506.2): wrong, only the first opponent defends.
    if gx_state::mutant::on("only-first-opponent-defends") {
        return (0..n).find(|&s| s != me);
    }
    None
}
