//! `gx-core::control::combat::afford::unpaid`: the board the cost of a declaration is paid on, on
//! which its chosen creatures are not attacking or blocking yet (CR 508.1i, 508.1k, 509.1e,
//! 509.1g).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Flow".

use gx_state::event::emit::{open_mark, unpaid};
use gx_state::event::{EmitDerived, Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::ce;
use gx_view::derive::{Buffer, DYN};

use crate::control::{Ctx, GameStore, StepError};

/// What `ask` answers on the board the seat pays on. While creatures are chosen, those chosen so
/// far have their combat status; when something may read it, they are out of combat for the
/// question, by events under an undo mark that is rolled back. Not by the frame's stage, as in the
/// payment itself: a listing leaves the control generation, the tag of its decision, as it is.
/// With no room for the mark or the events the board is asked as it is.
pub(in crate::control::combat) fn on_payment<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    R,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ask: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<R, StepError>,
) -> Result<R, StepError> {
    // Engine point (CR 508.1k, 509.1g): wrong, the offer counts those chosen before as attacking
    // or blocking.
    let wrong = gx_state::mutant::on("chosen-count-in-the-next-offer");
    let who = declaring(cx).filter(|&who| !wrong && next(cx, who, 0).is_some());
    let said = match who {
        Some(who) => out_of_combat(cx, who, ask)?,
        None => ask(cx)?,
    };
    // What was asked may have put the board otherwise, and back.
    super::super::pull(cx)?;
    Ok(said)
}

/// What `ask` answers with the creatures `who` names out of combat.
fn out_of_combat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: unpaid::Unpaid,
    ask: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<R, StepError>,
) -> Result<R, StepError> {
    let out = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
        let mut from = 0;
        while let Some((at, obj)) = next(cx, who, from) {
            let ev = Event::new(EventKind::RemoveFromCombat, 0).with_a(obj);
            cx.emit_with(&ev, &[])?;
            from = at + 1;
        }
        Ok(())
    };
    under_mark(cx, out, ask)?.or_else(|ask| {
        super::super::pull(cx)?;
        ask(cx)
    })
}

/// What `ask` answers on the board as `put` makes it, by events under an undo mark that is rolled
/// back, as a listed cast is judged with its card on the stack (`cast::on_stack`). They go through
/// `emit` alone, so nothing is replaced and nothing triggers. `ask` itself, not called, with no room
/// for the mark or the events. The caller brings the views up to date after it.
pub(super) fn under_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R, A>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    put: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<(), StepError>,
    ask: A,
) -> Result<Result<R, A>, StepError>
where
    A: FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<R, StepError>,
{
    cx.env.listing_memo.1 = 0;
    let Ok(h) = open_mark::<J, L, G>(cx.g, cx.log) else {
        return Ok(Err(ask));
    };
    let said = match put(cx) {
        Ok(()) => super::super::pull(cx).and_then(|()| ask(cx)).map(Ok),
        Err(StepError::Stall(_)) => Ok(Err(ask)),
        Err(e) => Err(e),
    };
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    cx.env.listing_memo.1 = 0;
    said
}

/// The combat status and the seat of the creatures being declared, when something on the board may read a
/// combat status: a layer effect over a status, or a condition read anew at each refresh
/// (CR 611.3a).
fn declaring<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Option<unpaid::Unpaid> {
    if cx.d.regions().fresh_mask() & DYN == 0 && !ce::status_scoped(&cx.d.view()) {
        return None;
    }
    let r = cx.g.regions();
    let f = r.frames.get(usize::from(r.control.top)..)?;
    let bit = match *f.first()? {
        k if k == unpaid::ATTACK.0 => status::ATTACKING,
        k if k == unpaid::BLOCK.0 => status::BLOCKING,
        _ => return None,
    };
    Some((bit, *f.get(unpaid::SEAT)?))
}

/// The first combat row from `from` on with a creature of `seat` whose status has `bit`, and the creature.
fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (bit, seat): unpaid::Unpaid,
    from: usize,
) -> Option<(usize, u32)> {
    let r = cx.g.regions();
    let mut rows = r.combatants.iter().enumerate().skip(from);
    rows.find(|(_, c)| {
        let slot = r.slots.get(usize::from(ObjRef::from_u32(c.obj).slot));
        c.obj != 0 && slot.is_some_and(|s| s.status & bit != 0 && s.controller() == seat)
    })
    .map(|(i, c)| (i, c.obj))
}
