//! A posing frame's `resume` with a decision's answer, by frame kind (04
//! "Algorithms"; W3-12).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Ctx, Decision, FrameKind, FrameRef, GameStore, StepError, activate, cast, choose, combat, game,
    priority, replace, resolve, sba, trigger,
};

/// What a frame's `resume` left: its frame in place, or gone (it popped
/// itself; W3-12).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resumed {
    /// The posing frame is still on the stack.
    Kept,
    /// The posing frame popped itself.
    Gone,
}

pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    d: Decision,
    code: u32,
) -> Result<Resumed, StepError> {
    match posing.kind {
        FrameKind::Game => game::resume(cx, posing, d, code).map(|()| Resumed::Kept),
        FrameKind::Priority => priority::resume(cx, posing, d, code).map(|()| Resumed::Kept),
        FrameKind::Resolve => resolve::resume(cx, posing, d, code).map(|()| Resumed::Kept),
        FrameKind::Choose => choose::resume(cx, posing, d, code).map(|()| Resumed::Kept),
        FrameKind::Replace => replace::resume(cx, posing, d, code).map(|()| Resumed::Gone),
        FrameKind::Sba => sba::resume(cx, posing, d, code).map(|()| Resumed::Kept),
        FrameKind::TriggerOrder => trigger::resume(cx, posing, d, code).map(|()| Resumed::Kept),
        FrameKind::Cast => cast::run::resume(cx, posing, d, code).map(|()| Resumed::Kept),
        FrameKind::Activate => activate::resume(cx, posing, code).map(|()| Resumed::Kept),
        FrameKind::DeclareAttackers => {
            combat::attack::resume(cx, posing, d, code).map(|()| Resumed::Kept)
        }
        FrameKind::DeclareBlockers => {
            combat::block::resume(cx, posing, d, code).map(|()| Resumed::Kept)
        }
        other => Err(StepError::Unbuilt(other)),
    }
}
