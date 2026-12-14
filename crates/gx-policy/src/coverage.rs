//! The `coverage` baseline: `fixed-commander`, except that at a mode, an
//! option or a "may" it sometimes takes another answer, so a run reaches
//! every branch of a card (not a policy to win with).
//!
//! Design: `docs/hld/26-policies.md` (baselines) and `docs/hld/00-overview.md`
//! (module map row `gx-policy`).
//!
//! # The spec
//!
//! [`Coverage`] asks [`Fixed::commander`] first. At a `Choose` decision whose
//! topic is [`Topic::Announce`] (a mode, an X, a kicker count or a gift,
//! CR 601.2b, 700.2a, 702.33a) or [`Topic::YesNo`] (an optional action or cost,
//! CR 117.12, 118.8, 609.3, 702.33a) with at least two listed codes, a
//! one [`draw`] with the `coverage` tag over `SHARE * (n - 1)` values leaves
//! the default answer one time in [`SHARE`], for a uniform pick among the
//! other `n - 1` codes. Every other decision,
//! and the other `SHARE - 1` of these, is `fixed-commander`'s answer, so a
//! mana window, a target and a priority are played as before.
//!
//! The answer is a function of `(cx.seed, cx.seat, cx.ordinal)` and the list,
//! like `random`'s, and the policy keeps `fixed-commander`'s memory only.
//! A run takes it as a `[[seat]]` with `policy = "coverage"` (the soak and
//! the ledger run read a run file's seats).

use gx_core::control::{DecisionKind, Topic};
use gx_encode::{Pending, SeatView};

use crate::draw::draw;
use crate::fixed::Fixed;
use crate::seed::tag;
use crate::{Ctx, Info, Policy, Tier};

/// One in `SHARE` of the options and modes leaves the default answer.
pub const SHARE: u32 = 2;

/// `coverage`'s description.
pub static INFO: Info = Info {
    name: "coverage",
    tier: Tier::Baseline,
    needs_autopay: false,
    needs_chars: false,
    memory_bytes: core::mem::size_of::<Fixed>() as u16,
};

/// `fixed-commander` that sometimes takes the other mode or option.
#[derive(Clone, Copy, Debug)]
pub struct Coverage {
    base: Fixed,
}

impl Coverage {
    /// A fresh policy.
    pub const fn new() -> Self {
        Coverage {
            base: Fixed::commander(),
        }
    }
}

impl Default for Coverage {
    fn default() -> Self {
        Self::new()
    }
}

/// The index to answer in place of `default` among `n` codes, or `default`:
/// one draw over `SHARE * (n - 1)` values, the first `n - 1` of which name
/// one of the other codes (so one time in `SHARE` it leaves the default).
pub fn depart(cx: &Ctx, n: usize, default: u16) -> u16 {
    let n = u32::try_from(n).unwrap_or(u32::MAX);
    if n < 2 {
        return default;
    }
    let k = draw(cx, tag::COVERAGE, SHARE.saturating_mul(n - 1));
    if k >= n - 1 {
        return default;
    }
    let other = if k >= u32::from(default) { k + 1 } else { k };
    other as u16
}

impl Policy for Coverage {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.base.reset(seed, seat);
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        let i = self.base.choose(v, p, cx);
        let optional =
            p.kind == DecisionKind::Choose && matches!(p.topic, Topic::Announce | Topic::YesNo);
        if optional {
            depart(cx, p.codes.len(), i)
        } else {
            i
        }
    }
}
