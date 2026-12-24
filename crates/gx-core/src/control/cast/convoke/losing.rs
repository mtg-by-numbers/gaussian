//! `gx-core::control::cast::convoke::losing`: the permanents that convoke or improvise could tap to help
//! to pay (CR 702.51a, 702.126a), for the test of whether a payment stands with any answer.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use gx_prog::spell::GENERIC;

use super::super::super::activate::Helps;
use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{each_untapped, grant, needed_mask, pull_tap_repl};

/// Those of `seat` that could be tapped to help to pay for the spell in frame `f`; `None` where a tap
/// may not do that.
pub(in crate::control) fn helps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Option<Helps>, StepError> {
    let (mut helps, mut room) = (Helps::NONE, true);
    let tp = grant::frame_info(cx, f, true)?;
    let Some(tp) = tp.filter(|tp| tp.has(cx.env.derive.prog, false)) else {
        return Ok(Some(helps));
    };
    if pull_tap_repl(cx)? {
        return Ok(None);
    }
    let plan = cx.read_plan(usize::from(f.at)).saturating_pips();
    let of = needed_mask(&plan) | 1 << GENERIC;
    each_untapped(cx, tp, seat, |s, pips| room &= helps.push(s, pips & of))?;
    Ok(room.then_some(helps))
}
