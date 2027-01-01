//! `gx-core::control::choose::judged`: pick lists whose next picks and end depend on what is picked
//! already, not on a count: a crew or saddle cost, by the power the picks add up to
//! (`activate::power`, CR 702.122a), and what untaps under a limit (`step::untap::limit`, CR 502.3).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::activate::power;
use crate::control::step::untap::limit;
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::Sink;

/// Such a list, with what judges it. This crate has no allocator to box the picks' powers, so Clippy's
/// variant-size heuristic is off.
#[allow(clippy::large_enum_variant)]
pub(super) enum Judged {
    /// The total power of the picks.
    Power(power::List),
    /// The limits on what untaps, read by whoever asks: they are large, and most prompts have none.
    Untap,
}

/// What judges the `Choose` frame at `at`, if it is such a list.
pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<Judged> {
    if let Some(p) = power::of(cx, at) {
        return Some(Judged::Power(p));
    }
    limit::is_list(cx, at).then_some(Judged::Untap)
}

/// Whether the list has a pick left.
pub(super) fn left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    j: &Judged,
) -> Result<bool, StepError> {
    match j {
        Judged::Power(p) => Ok(power::open(cx, at, p).iter().any(|&w| w != 0)),
        Judged::Untap => limit::left(cx, at),
    }
}

/// The list's decisions in canonical order.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    j: &Judged,
    sink: &mut Sink,
) -> Result<(), StepError> {
    match j {
        Judged::Power(p) => {
            power::list(cx, at, p, sink);
            Ok(())
        }
        Judged::Untap => limit::list(cx, at, sink),
    }
}

/// Answers the list's decision.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    j: &Judged,
    action: u32,
) -> Result<(), StepError> {
    match j {
        Judged::Power(p) => power::answer(cx, at, p, action),
        Judged::Untap => limit::answer(cx, at, action),
    }
}
