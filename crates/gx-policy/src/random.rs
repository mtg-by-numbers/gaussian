//! The `random` baseline: uniform over the legal list.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).

use gx_encode::{Pending, SeatView};

use crate::draw::draw;
use crate::seed::tag;
use crate::{Ctx, Info, Policy, Tier};

/// Uniform over the listed actions, by [`draw`] with the `random` tag. No
/// memory: the answer is a function of `(seed, seat, ordinal)` and the
/// list's length.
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
