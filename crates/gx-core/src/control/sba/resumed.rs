//! The `Sba` frame below a `Replace` frame that just finished (CR 704.3,
//! 514.3a, 117.5; 09 "Pass").

use super::{COUNT, FrameKind, STEP, stage};
use crate::act::Acted;
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// Tells the `Sba` frame below a `Replace` frame that just finished how its
/// pass ended: a batch that waited on a choice and
/// then emitted nothing, or only bookkeeping rows (the `count` of the frame
/// head, written by `propose`), performed nothing, so the frame pops quiet
/// and the 117.5 loop ends (CR 704.3) instead of gathering the same state;
/// a cleanup `Step` below gets no `ACTED` (CR 514.3a). A batch that waits
/// again may have left one player, who wins at once (CR 104.2a, [`super::waits`]). Any other frame, or a
/// batch that performed an action, is left as is.
pub fn resumed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    acted: Acted,
) -> Result<(), StepError> {
    super::super::resolve::draw_replaced(cx, acted)?;
    let Acted::Done { emitted, .. } = acted else {
        let below = cx.top().and_then(|t| cx.frame(t.below));
        return match below.filter(|f| f.kind == FrameKind::Sba) {
            Some(f) => super::waits(cx, f).map(|_| ()),
            None => Ok(()),
        };
    };
    match cx.top() {
        Some(f)
            if f.kind == FrameKind::Sba
                && matches!(
                    cx.read(f.at as usize + STEP, 1) as u8,
                    stage::DONE | stage::LEAVE
                )
                && usize::from(emitted) <= cx.read(f.at as usize + COUNT, 2) as usize =>
        {
            cx.set(f.at as usize + STEP, 1, u64::from(stage::DROPPED))
        }
        Some(f)
            if f.kind == FrameKind::Cast && f.pc == super::super::cast::stage::MANA
                || f.kind == FrameKind::Activate && f.pc == super::super::activate::stage::MANA =>
        {
            super::super::cast::convoke::resumed(cx, f, acted)
        }
        Some(f) if f.kind == FrameKind::Cast && f.pc == super::super::cast::stage::COSTS => {
            super::super::cast::costs::resumed(cx, f, acted)
        }
        _ => Ok(()),
    }
}

/// Tells the `Sba` frame `f` that a text is followed in place of an action of its batch: the pass
/// performed something, so the actions are checked again before a player gets priority, whatever the
/// rows behind the text emit (CR 704.3). Any other frame is left as is.
pub fn followed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: Option<FrameRef>,
) -> Result<(), StepError> {
    match f {
        Some(f) if f.kind == FrameKind::Sba => {
            cx.set(f.at as usize + STEP, 1, u64::from(stage::FOLLOWED))
        }
        _ => Ok(()),
    }
}
