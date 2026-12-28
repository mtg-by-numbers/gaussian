//! `gx-core::control::leave::withdraw`: what a departure does to the
//! decisions and frames that were open when it came (CR 104.3a, 800.4a):
//! a leaver's own open cast or activation is rolled back first (another
//! seat's open one defers the departure, #433), every pending decision is
//! withdrawn after, and a left seat's mana ability on top is popped.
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
/// and, at a target stage, goes back to ordering when the ability ceased
/// with its controller; the declarations find nothing of a left seat's to
/// declare; `Mulligan` passes to the next live seat. One header read when
/// no decision is pending. A cast's or activation's decisions never reach
/// here: the frame was the leaver's and rolled back first, or another
/// seat's and the departure waited ([`abandon_casts`]). A `Replace`
/// frame that is not the top one (a departure batch that waits on a choice
/// of its own) is never popped from under another: its applied sets are
/// translated in-place ([`super::super::replace::translate_buried`]), and
/// it is rebuilt once the frame above it commits and pops (#374). A `Replace`
/// frame whose choice is not posed yet has none to withdraw, and its rows are
/// brought up to date all the same ([`unposed`]).
pub(super) fn withdraw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    keys: Option<&super::super::replace::Keys>,
) -> Result<(), StepError> {
    let Some(d) = cx.decision()? else {
        return unposed(cx, keys);
    };
    let left = !seat_in(cx.live_mask(), d.seat);
    cx.answer(d.frame, WITHDRAWN)?;
    crate::legal::clear_tag(cx.env.legal_tag);
    let top = cx.top().is_some_and(|t| t.at == d.frame);
    if let Some(f) = cx.frame(d.frame) {
        super::super::sba::legend::departed(cx, f)?;
    }
    match cx.frame(d.frame) {
        Some(f) if f.kind == FrameKind::TriggerOrder => {
            super::super::trigger::withdrawn(cx, f, left)
        }
        Some(f) if top => match (super::super::replace::entry_replace_frame(cx, f), keys) {
            (Some(r), Some(keys)) => {
                if f.kind == FrameKind::Choose {
                    cx.pop()?;
                }
                super::super::replace::rebuilt(cx, r, keys)
            }
            _ => Ok(()),
        },
        Some(f) => match (super::super::replace::entry_replace_frame(cx, f), keys) {
            (Some(r), Some(keys)) => super::super::replace::translate_buried(cx, r, keys),
            _ => Ok(()),
        },
        _ => Ok(()),
    }
}

/// CR 800.4a: seats left while the `Replace` frame `keys` were read from had no
/// choice posed, because the departure before this one had just built it again.
/// It is built again once more, or translated when a frame is above it.
fn unposed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    keys: Option<&super::super::replace::Keys>,
) -> Result<(), StepError> {
    let Some((keys, f)) = keys.and_then(|k| Some((k, cx.frame(k.at)?))) else {
        return Ok(());
    };
    if cx.top().is_some_and(|t| t.at == f.at) {
        super::super::replace::rebuilt(cx, f, keys)
    } else {
        super::super::replace::translate_buried(cx, f, keys)
    }
}

/// What [`abandon_casts`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abandon {
    /// No mark of another seat was open: the leavers' own outermost open
    /// cast, activation or payment (if any) was rolled back.
    Done,
    /// Another seat's cast, activation or attack or block payment is open:
    /// nothing was rolled back, and the departure waits until it closes.
    Blocked,
}

/// CR 104.3a, 800.4a, 601.2, 602.2, 608.2b, 734.1 (#433): only the leavers'
/// own open frames are rolled back before a departure. A marked frame (a
/// `Cast`, a marked `Activate`, an open attack or block payment) is a
/// leaver's when its seat (the caster, or the declaring seat) is in `mask`,
/// or when the decision posed right now is a leaver's own (its seat, not
/// the seat answering it: CR 724.1 lets another seat answer): the
/// departure cannot wait on a decision only the leaver can make. When
/// every marked frame is a leaver's, the outermost one's mark is rolled
/// back (the card back where it was, every payment undone) and the
/// departure follows, never inside a mark a later rollback would undo.
/// When any is another seat's (a bystander's), nothing is rolled back and
/// [`Abandon::Blocked`] says the departure waits: the departure written
/// inside that mark would be undone by the cast's own later rollback (a
/// cancelled or illegal cast, 601.2, 734.1), so the concession is made
/// once the mark closes, and the cast's targets are checked on resolution
/// as usual (608.2b). Casts do not nest across seats, so a leaver's frame
/// under a bystander's is never found; if it were, it blocks too. Nothing
/// is read while no mark is open; otherwise one walk of the control stack,
/// on a departure only.
pub fn abandon_casts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<Abandon, StepError> {
    let Some(h) = walk(cx, mask)? else {
        return Ok(Abandon::Blocked);
    };
    if let Some(h) = h {
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, gx_state::journal::MarkHandle(h))?;
    }
    Ok(Abandon::Done)
}

/// Whether a departure of seats `mask` waits now ([`abandon_casts`] would
/// return [`Abandon::Blocked`]): read-only, so a host can tell a deferred
/// concession from one with nothing to do.
pub fn blocked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<bool, StepError> {
    walk(cx, mask).map(|h| h.is_none())
}

/// The control-stack walk of [`abandon_casts`]: `None` when a bystander's
/// marked frame is open, else the outermost leaver mark, if any.
fn walk<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<Option<Option<u32>>, StepError> {
    use gx_state::journal::MarkOps;
    use gx_state::store::d05_cast_resolve::CastFrame;
    if !cx.g.regions().mb.is_open() {
        return Ok(Some(None));
    }
    // A decision that is a leaver's own makes every open frame the leaver's.
    let decides = cx.decision()?.is_some_and(|d| seat_in(mask, d.seat));
    let (flags_at, mark_at, seat_at) = (
        offset_of!(CastFrame, flags),
        offset_of!(CastFrame, mark),
        offset_of!(CastFrame, seat),
    );
    let mut at = cx.top();
    let mut mark = None;
    for _ in 0..=u8::MAX {
        let Some(f) = at else {
            break;
        };
        let base = f.at as usize;
        let found = match f.kind {
            FrameKind::Cast => Some((
                cx.read(base + mark_at, 4) as u32,
                cx.read(base + seat_at, 1) as u8,
            )),
            FrameKind::Activate
                if super::super::activate::flag::marked(cx.read(base + flags_at, 1) as u8) =>
            {
                Some((
                    cx.read(base + mark_at, 4) as u32,
                    cx.read(base + seat_at, 1) as u8,
                ))
            }
            FrameKind::DeclareAttackers => super::super::combat::attack::open_mark_handle(cx, base),
            FrameKind::DeclareBlockers => super::super::combat::block::open_mark_handle(cx, base),
            _ => None,
        };
        if let Some((h, seat)) = found {
            if !decides && !seat_in(mask, seat) {
                return Ok(None);
            }
            mark = Some(h);
        }
        if f.below == gx_state::event::emit::frame::NONE_BELOW {
            break;
        }
        at = cx.frame(f.below);
    }
    Ok(Some(mark))
}
