//! The one seeded draw every policy uses.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the
//! seeding contract is [`crate::seed`].

use crate::Ctx;
use crate::seed::{child, decision_seed};

/// A number below `bound` (0 when `bound` is 0), a pure function of the
/// decision (`cx.seed`, `cx.seat`, `cx.ordinal`) and `salt`: the decision
/// seed's child under the tag `salt`, its high 32 bits scaled to `bound`
/// (`((h >> 32) * bound) >> 32`).
///
/// This is the only randomness a policy may use. It has no state, so a
/// policy's answer does not depend on what it answered before; game
/// randomness (shuffles, coins) is the driver's `ChanceSource`, never a
/// policy's. `salt` is a constant per use ([`crate::seed::tag`]); two draws
/// in one decision use two salts.
pub fn draw(cx: &Ctx, salt: u64, bound: u32) -> u32 {
    let d = decision_seed(cx.seed, cx.seat, u64::from(cx.ordinal));
    let h = child(d, salt);
    (((h >> 32) * u64::from(bound)) >> 32) as u32
}
