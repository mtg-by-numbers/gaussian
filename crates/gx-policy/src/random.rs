//! The `random` baseline: uniform over the legal list.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! # The spec
//!
//! For each posed decision over `n = p.codes.len()` legal codes, listed
//! whole in canonical order, [`Random`] answers index `i` with probability
//! `1/n`, from [`draw`] with the `random` tag: the answer is a function of
//! `(cx.seed, cx.seat, cx.ordinal)` and `n` alone. It reads no view and no
//! store (`_v`) and keeps no memory ([`Info::memory_bytes`] is 0), and
//! there is no generator state, so nothing correlates one decision with
//! the next or one seat with another.
//!
//! Attackers and blockers are posed one code at a time (D16), so
//! "uniform" here is uniform per posed decision, not uniform over a whole
//! declaration. A priority list includes its `MANA` codes (D17), so a
//! uniform answer takes them too.
//!
//! # The driver's duty
//!
//! `Pending` carries no `count`, so a policy cannot tell whether its list
//! was cut short: a driver that lists fewer codes than `d.count` makes this
//! policy uniform over a prefix rather than over the decision. A driver
//! lists every code, and [`answer`](crate::answer) then clamps the answer
//! to `min(d.count, codes.len())`. The walk counts a shortfall in its
//! `truncated` counter (`crates/gx-search/src/playout.rs`).
//!
//! `tests/random_uniform.rs` checks the histogram against the 0.999
//! chi-square quantile over fixed seeds, and `docs/seeding.md` says how a
//! harness seeds a series of games.

use gx_encode::{Pending, SeatView};

use crate::draw::draw;
use crate::seed::tag;
use crate::{Ctx, Info, Policy, Tier};

/// Uniform over the listed actions, by [`draw`] with the `random` tag. No
/// memory: the answer is a function of `(seed, seat, ordinal)` and the
/// list's length. The spec is in the module docs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Random;

/// `random`'s description.
pub static INFO: Info = Info {
    name: "random",
    tier: Tier::Baseline,
    needs_autopay: true,
    needs_chars: false,
    memory_bytes: 0,
};

impl Policy for Random {
    fn info(&self) -> &'static Info {
        &INFO
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {}
    fn choose(&mut self, _v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        let n = u32::try_from(p.codes.len()).unwrap_or(u32::MAX);
        draw(cx, tag::RANDOM, n) as u16
    }
}
