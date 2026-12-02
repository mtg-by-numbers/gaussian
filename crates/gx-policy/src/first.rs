//! The `first` baseline: always entry 0.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).

use gx_encode::{Pending, SeatView};

use crate::{Ctx, Info, Policy, Tier};

/// Always answers 0: keep the hand, pass priority, the first listed
/// attacker, the first listed option.
#[derive(Clone, Copy, Debug, Default)]
pub struct First;

/// `first`'s description.
pub static INFO: Info = Info {
    name: "first",
    tier: Tier::Baseline,
    needs_autopay: true,
    needs_chars: false,
    memory_bytes: 0,
};

impl Policy for First {
    fn info(&self) -> &'static Info {
        &INFO
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {}
    fn choose(&mut self, _v: &SeatView<'_>, _p: &Pending<'_>, _cx: &Ctx) -> u16 {
        0
    }
}
