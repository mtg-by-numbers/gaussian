//! `gx-core::control::leave::withdraw`: what a departure does to the
//! decisions and frames that were open when it came (CR 104.3a, 800.4a):
//! a leaver's own open cast or activation is rolled back first (another
//! seat's open one defers the departure, #433, but not a payment in a
//! resolution, [`beside_payment`]), every pending decision is
//! withdrawn after, and a left seat's mana ability on top is popped.
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md)
//! "Algorithms" (the withdrawal paragraph and its table); module map row
//! in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_state::event::emit::leave_cause;
use gx_state::event::{EmitError, EmitStore, Event, EventKind, emit, next_batch};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, DecisionKind, FrameKind, FrameRef, GameStore, StepError};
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
/// no decision is pending. A cast's or activation's decision reaches
/// here only when a leaver was to choose its mode or a target and another
/// player is left ([`passes_on`]): the frame asks its controller to name
/// one. Else the frame was the leaver's and rolled back first, or another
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
/// departure cannot wait on a decision only the leaver can make (a mode or a
/// target goes to another player instead where one is left, [`passes_on`]). When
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
        back_to(cx, MarkHandle(h))?;
    }
    Ok(Abandon::Done)
}

/// The mark of a live player's cast or activation that only asked one of the seats `mask` to choose its
/// mode or a target, when they can leave in the middle of it (CR 800.4g, 601.2b, 601.2c): another
/// player is left for the controller to name, so the cast need not go back. It does go back when the
/// spell, or the source of the ability, is a leaver's own object, which leaves with them (800.4a).
/// A choice about paying is never passed on.
pub(super) fn passes_on<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<Option<MarkHandle>, StepError> {
    use super::super::{activate, cast};
    use gx_state::store::ObjRef;
    use gx_state::store::d05_cast_resolve::CastFrame;
    let Some(d) = cx.decision()?.filter(|d| seat_in(mask, d.seat)) else {
        return Ok(None);
    };
    let Some(f) = cx.frame(d.frame).filter(|f| {
        f.kind == FrameKind::Cast && matches!(f.pc, cast::stage::ANNOUNCE | cast::stage::TARGETS)
            || f.kind == FrameKind::Activate && f.pc == activate::stage::TARGETS
    }) else {
        return Ok(None);
    };
    let base = usize::from(f.at);
    let caster = cx.read(base + offset_of!(CastFrame, seat), 1) as u8;
    let mark = cx.read(base + offset_of!(CastFrame, mark), 4) as u32;
    let o = ObjRef::from_u32(cx.read(base + offset_of!(CastFrame, obj), 4) as u32);
    let others = cx.live_mask() & !mask & !(1u8 << (caster & 7));
    let r = cx.g.regions();
    let theirs = r
        .slots
        .get(usize::from(o.slot))
        .is_none_or(|s| seat_in(mask, s.owner()));
    // The one open mark of a frame: the outermost is this one's.
    let alone =
        !seat_in(mask, caster) && others != 0 && !theirs && walk(cx, mask)? == Some(Some(mark));
    // Engine point (CR 800.4g): wrong, the whole cast goes back with the player who was asked.
    let back = gx_state::mutant::on("cast-goes-back-with-its-chooser");
    Ok((alone && !back).then_some(MarkHandle(mark)))
}

/// The mark of a payment that another player makes in a resolution, when no other mark is open (CR 104.3a, 118.12,
/// 608.2d): seats `mask` leave beside it, and it goes on. A cast or an activation still makes them wait
/// ([`abandon_casts`], #433), and so does a mana ability with a mark of its own inside the payment.
pub(super) fn beside_payment<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<Option<MarkHandle>, StepError> {
    use super::super::activate::flag::COST_ONLY;
    use gx_state::journal::MarkOps;
    use gx_state::store::d05_cast_resolve::CastFrame;
    if !cx.g.regions().mb.is_open() || cx.decision()?.is_some_and(|d| seat_in(mask, d.seat)) {
        return Ok(None);
    }
    let mut mark = None;
    let mut at = cx.top();
    while let Some(f) = at {
        at = cx.frame(f.below);
        let Some((h, seat)) = marked(cx, f) else {
            continue;
        };
        let flags = cx.read(usize::from(f.at) + offset_of!(CastFrame, flags), 1) as u8;
        // A special action has the flag too, but nothing resolves under it.
        let pays = f.kind == FrameKind::Activate
            && flags & COST_ONLY != 0
            && at.is_some_and(|b| b.kind == FrameKind::Resolve);
        if mark.is_some() || !pays || seat_in(mask, seat) {
            return Ok(None);
        }
        mark = Some(MarkHandle(h));
    }
    // Engine point (CR 104.3a): wrong, a payment in a resolution keeps everybody in the game.
    Ok(mark.filter(|_| !gx_state::mutant::on("payment-holds-a-bystander")))
}

/// Writes that those of the seats `mask` who have just left under mark `h` stay gone when the cast is taken back
/// later: the rollback brings their `SeatLeaves` back and owes the rest of the departure again ([`owe_rest`])
/// (03-events-journal "Keep records"; CR 734.1 reverses a cast, never a concession, 104.3a).
pub(super) fn keep_gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
    h: MarkHandle,
) -> Result<(), StepError> {
    use gx_state::journal::MarkOps;
    let gone = mask & super::tail_state(cx.g).1;
    // Engine point (CR 104.3a): wrong, a cast taken back brings the player who left back.
    if gone == 0 || gx_state::mutant::on("cast-back-brings-its-chooser-back") {
        return Ok(());
    }
    let mut out = [Event::ZERO; 8];
    let n = super::batch::stage_leaves(&mut out, gone, leave_cause::CONCEDE, false)?;
    let kept =
        cx.g.regions()
            .mb
            .push_keep_of(h, 0, out.get(..n).unwrap_or(&[]));
    kept.map(|_| ()).map_err(StepError::Stall)
}

/// Owes the rest of the departures that a rollback has just brought back (`keeps`, [`keep_gone`]): once, however
/// many left under that mark. The step loop lands it before the next decision ([`super::leave_rest`]).
/// Returns the seats.
#[cold]
pub(crate) fn owe_rest<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    keeps: &[Event],
) -> Result<u8, EmitError> {
    let gone = keeps
        .iter()
        .filter(|e| e.event_kind() == Some(EventKind::SeatLeaves))
        .fold(0, |m, e| m | e.b as u8);
    if gone != 0 {
        let mut ev = super::tail_owed(true);
        ev.batch = next_batch(g)?;
        emit::<J, L, G>(g, d, log, &ev, &[])?;
    }
    Ok(gone)
}

/// Rolls the open cast or activation with mark `h` back (CR 734.1). What triggered on a departure in the middle
/// of it (CR 104.3a, 603.2) was undone with the cast, but the departure was not ([`keep_gone`]): it triggers again.
pub(in crate::control) fn back_to<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    h: MarkHandle,
) -> Result<(), StepError> {
    let gone = crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    // Engine point (CR 603.2): wrong, a cast taken back loses what triggered on the departure in it.
    if gone == 0 || gx_state::mutant::on("cast-back-forgets-who-lost") {
        return Ok(());
    }
    heard_again(cx, gone)
}

/// Whether a player left in the middle of the cast whose frame is at `at` ([`keep_gone`]).
#[cold]
pub(in crate::control) fn gone_since<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    use gx_state::journal::MarkOps;
    use gx_state::store::d05_cast_resolve::CastFrame;
    let h = MarkHandle(cx.read(at + offset_of!(CastFrame, mark), 4) as u32);
    // Engine point (CR 608.2b): wrong, a target that left with its player takes the cast back.
    !gx_state::mutant::on("departed-target-takes-the-cast-back")
        && cx.g.regions().mb.keeps_kind(h, EventKind::SeatLeaves)
}

/// Finds the triggers of the departures of seats `gone`, whose `SeatLeaves` are written already.
#[cold]
fn heard_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    gone: u8,
) -> Result<(), StepError> {
    use crate::act::lki::LeftRows;
    let batch = cx.batch()?;
    let mut out = [Event::ZERO; 8];
    let n = super::batch::stage_leaves(&mut out, gone, leave_cause::CONCEDE, false)?;
    let rows = out.get_mut(..n).unwrap_or(&mut []);
    rows.iter_mut().for_each(|ev| ev.batch = batch);
    let (rows, left) = (&*rows, LeftRows::default());
    crate::trigger::with_matches(n, |m| -> Result<(), crate::trigger::TrigError> {
        let derive = &mut cx.env.derive;
        crate::trigger::look_back(cx.g, cx.d, derive, rows, batch, m)?;
        crate::trigger::pend::<J, L, G>(cx.g, cx.d, cx.log, (rows, left), batch, m)?;
        crate::trigger::after_write::<J, L, G>(cx.g, cx.d, cx.log, derive, (rows, left), batch, m)
    })
    .map_err(crate::trigger::step_error)
}

/// Whether a departure of seats `mask` that [`super::leave`] did not make waits ([`abandon_casts`] returned
/// [`Abandon::Blocked`]): read-only, so a host can tell a deferred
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
    if !cx.g.regions().mb.is_open() {
        return Ok(Some(None));
    }
    // A decision that is a leaver's own makes every open frame the leaver's; so does a declaration of blockers
    // that a leaver makes for another player: it starts again (CR 509.1a). Any other decision that a leaver
    // answers is still its seat's own, whose open cast or activation goes on (CR 800.4a).
    // Engine point (CR 104.3a): wrong, who chooses another player's blocks can't leave.
    let kept = || gx_state::mutant::on("block-chooser-cannot-leave");
    let decides = cx.decision()?.is_some_and(|d| {
        let blocks = d.kind == DecisionKind::DeclareBlockers;
        seat_in(mask, d.seat) || blocks && seat_in(mask, d.answerer) && !kept()
    });
    let mut at = cx.top();
    let mut mark = None;
    for _ in 0..=u8::MAX {
        let Some(f) = at else {
            break;
        };
        if let Some((h, seat)) = marked(cx, f) {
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

/// The undo mark that frame `f` holds open, and whose it is: the caster's, or the declaring or paying seat's.
fn marked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(u32, u8)> {
    use super::super::{activate::flag, combat};
    use gx_state::store::d05_cast_resolve::CastFrame;
    let base = usize::from(f.at);
    match f.kind {
        FrameKind::DeclareAttackers => return combat::attack::open_mark_handle(cx, base),
        FrameKind::DeclareBlockers => return combat::block::open_mark_handle(cx, base),
        FrameKind::Cast => {}
        FrameKind::Activate
            if flag::marked(cx.read(base + offset_of!(CastFrame, flags), 1) as u8) => {}
        _ => return None,
    }
    Some((
        cx.read(base + offset_of!(CastFrame, mark), 4) as u32,
        cx.read(base + offset_of!(CastFrame, seat), 1) as u8,
    ))
}
