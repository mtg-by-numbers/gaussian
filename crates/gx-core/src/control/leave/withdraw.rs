//! `gx-core::control::leave::withdraw`: what a departure does to the
//! decisions and frames that were open when it came (CR 104.3a, 800.4a):
//! an open cast or activation is rolled back first, every pending decision
//! is withdrawn after, and a left seat's mana ability on top is popped.
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md)
//! "Algorithms" (the withdrawal paragraph and its table); module map row
//! in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, FrameKind, GameStore, StepError};
use super::seat_in;

/// CR 605.3b, 800.4a (#375): a mana ability with no cost part past mana and
/// `{T}` pays under no undo mark, so [`abandon_casts`] cannot roll it back.
/// Once the departure and the withdrawal ran, each such `Activate` frame of
/// a left seat on top is popped at once. One top-frame read on a departure
/// only. A frame that is not on top (it waits under another seat's open
/// choice) stops when it runs next: `activate::run` pops an unmarked mana
/// ability of a seat that left.
pub(super) fn drop_mana_abilities<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    use gx_state::store::d05_cast_resolve::CastFrame;
    let (flags_at, seat_at) = (offset_of!(CastFrame, flags), offset_of!(CastFrame, seat));
    for _ in 0..=u8::MAX {
        let Some(f) = cx.top().filter(|f| f.kind == FrameKind::Activate) else {
            break;
        };
        let fl = cx.read(f.at as usize + flags_at, 1) as u8;
        let seat = cx.read(f.at as usize + seat_at, 1) as u8;
        if super::super::activate::flag::marked(fl) || seat_in(cx.live_mask(), seat) {
            break;
        }
        cx.pop()?;
    }
    Ok(())
}

/// `ChoiceMade`'s code for a decision withdrawn by a departure, whoever
/// its answerer: no action of any legal list.
pub const WITHDRAWN: u32 = u32::MAX;

/// CR 104.3a, 800.4a, 117.5: after a departure every pending decision is
/// withdrawn, whoever its answerer (one `ChoiceMade` with [`WITHDRAWN`],
/// the frame unchanged, and the cached legal list retired), so its posing
/// frame runs again and re-reads the store (13 "Leave", one row per
/// decision kind): `Priority` clears its loop-done flag and runs CR 117.5's
/// loop before priority is given (to the same holder, when it is still in
/// the game); `Choose` skips a left seat (its APNAP turn passes); the `Sba`
/// pass re-finds its legend and commander choices without the left seats'
/// objects; the top `Replace` frame is rebuilt ([`super::super::replace::rebuilt`]:
/// the rows that cannot happen any more drop, the rest keep their applied
/// sets in the new entry numbers through `keys`, and the next choice goes
/// to its decider now); `TriggerOrder` drops a left seat's rows (800.4d)
/// and, at a target stage, goes back to ordering, since the ability ceased
/// with its controller; the declarations find nothing of a left seat's to
/// declare; `Mulligan` passes to the next live seat. One header read when
/// no decision is pending. A cast's or activation's decisions never reach
/// here: the frame was rolled back first ([`abandon_casts`]). A `Replace`
/// frame that is not the top one (a departure batch that waits on a choice
/// of its own) is left for its turn, never popped from under another.
pub(super) fn withdraw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    keys: Option<&mut super::super::replace::Keys>,
) -> Result<(), StepError> {
    let Some(d) = cx.decision()? else {
        return Ok(());
    };
    let left = !seat_in(cx.live_mask(), d.answerer);
    cx.answer(d.frame, WITHDRAWN)?;
    crate::legal::clear_tag(cx.env.legal_tag);
    let top = cx.top().is_some_and(|t| t.at == d.frame);
    match cx.frame(d.frame) {
        Some(f) if f.kind == FrameKind::TriggerOrder && left => {
            super::super::trigger::withdrawn(cx, f)
        }
        Some(f) if f.kind == FrameKind::Replace && top => match keys {
            Some(keys) => super::super::replace::rebuilt(cx, f, keys),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

/// CR 104.3a, 800.4a, 601.2, 602.2, 734.1: a cast or a stack ability's
/// activation that any seat is still making is rolled back to its mark
/// before the departure (the card back where it was, every payment undone;
/// the caster keeps priority), so the departure is never inside a mark a
/// later rollback would undo: not the leaver's own, nor another seat's
/// whose payment or target check the departure makes fail. A leaver's card
/// then ceases from its zone. The outermost such frame's mark is taken.
/// Nothing is read while no mark is open; otherwise one walk of the control
/// stack, on a departure only.
pub(super) fn abandon_casts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    use gx_state::journal::MarkOps;
    use gx_state::store::d05_cast_resolve::CastFrame;
    if !cx.g.regions().mb.is_open() {
        return Ok(());
    }
    let (flags_at, mark_at) = (offset_of!(CastFrame, flags), offset_of!(CastFrame, mark));
    let mut at = cx.top();
    let mut mark = None;
    for _ in 0..=u8::MAX {
        let Some(f) = at else {
            break;
        };
        let base = f.at as usize;
        let found = match f.kind {
            FrameKind::Cast => Some(cx.read(base + mark_at, 4) as u32),
            FrameKind::Activate
                if super::super::activate::flag::marked(cx.read(base + flags_at, 1) as u8) =>
            {
                Some(cx.read(base + mark_at, 4) as u32)
            }
            FrameKind::DeclareAttackers => super::super::combat::attack::open_mark_handle(cx, base),
            FrameKind::DeclareBlockers => super::super::combat::block::open_mark_handle(cx, base),
            _ => None,
        };
        if let Some(h) = found {
            mark = Some(h);
        }
        if f.below == gx_state::event::emit::frame::NONE_BELOW {
            break;
        }
        at = cx.frame(f.below);
    }
    if let Some(h) = mark {
        gx_state::event::rollback::<J, L, G>(
            cx.g,
            cx.d,
            cx.log,
            gx_state::journal::MarkHandle(h),
            &mut [],
            &[],
        )?;
    }
    Ok(())
}
