//! `gx-core::control::no_answer`: a question of an announcement with no answer is
//! never asked (05 "no dead end").
//!
//! A spell or an ability whose required target or mode has no legal choice cannot be
//! finished. Its handler normally knows that before it asks; this is the one
//! place every question passes, so it also holds for a way into it nobody
//! thought of: a cast or an activation is taken back (CR 601.2, 602.2, 734.1), a
//! triggered ability is removed (CR 603.3c, 603.3d), and a copy keeps the
//! target it has (CR 707.10c).
//!
//! The net hides nothing: each time it holds, the monitor of offers notes it (clause 3 of
//! `R-OFF-4`), so the checks that arm the monitors fail on whatever offered the play. Only a
//! departure in the middle of the announcement excuses it (CR 800.4g).
//!
//! Cost: one comparison for each question asked, nothing else until a list is empty.

use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::monitor::{armed, note};
use gx_state::rng::ChanceSource;

use super::monitor::{self, Id};
use super::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate, cast, leave, trigger};

/// Ends the announcement whose question at `f` lists no answer; whether it did.
/// False for a frame that announces nothing: its question is posed as it is, and the
/// monitor sees it (clause 1).
#[cold]
#[inline(never)]
pub(super) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let watched = monitor::LIVE && armed() & Id::OfferList.bit() != 0;
    // A player who left in the middle took the last answer along: nothing wrong was offered (CR 800.4g).
    let left = watched
        && matches!(f.kind, FrameKind::Cast | FrameKind::Activate)
        && leave::gone_since(cx, usize::from(f.at));
    match f.kind {
        FrameKind::Cast => {
            if !cast::keep_unlisted(cx, f)? {
                cast::abandon(cx, f)?;
            }
        }
        FrameKind::Activate => activate::take_back(cx, f)?,
        FrameKind::TriggerOrder => {
            if !trigger::targets::take_off(cx, f)? {
                return Ok(false);
            }
        }
        _ => return Ok(false),
    }
    // What led here offered a play that cannot be finished: ended, but never unseen.
    if watched && !left {
        note(Id::OfferList as u8, 3, f.kind as u32);
    }
    Ok(true)
}
