//! `gx-core::control::follow::while_out`: a borrowed permanent that is back with
//! its base controller while it is phased out (CR 302.6, 702.26d, 702.26f).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) "Control follow".
//!
//! Phasing changes no control (702.26d), and what gave another player control may
//! end while the permanent is out (702.26f). The store keeps the player it phased
//! out under until it phases in, so nothing else says whether that end came before
//! or after the base controller's turn began. [`turn_began`] says it: in the untap
//! step of a turn, or where that step is skipped, each phased-out permanent that layer 2 gives back to that player gets the
//! fact [`facts::HELD_WHILE_OUT`]. The `ControlChange` fold reads it, and the next
//! walk of [`super::sync`] clears it, used or not.
//!
//! Only the base controller is marked. No effect reaches a phased-out permanent
//! (702.26e), so control that is back at its base stays there and the mark needs no
//! owner. A borrower whose own borrowing shows again under one that ended is not
//! marked: the permanent counts as new for them until their next turn begins.
//!
//! Nothing ends or changes control between a turn's begin, with the durations that end
//! with it, and the walk of that turn's untap step for what is phased out (CR 502.1), so
//! that walk asks, and only where it meets a phased-out permanent: any other game pays nothing.
//! With a control change in the game too, one more walk over the battlefield and one event per
//! permanent marked.

use gx_state::event::emit::attached_to;
use gx_state::event::{Event, EventKind as K};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, Facts, ViewId};

use crate::control::{Ctx, GameStore, StepError};

/// The seat [`super::gather`] lists for a permanent whose mark is done with.
pub(super) const SETTLED: u8 = u8::MAX;

/// Whether the permanent in slot `si`, whose store controller is its layer-2
/// controller, still has the mark: control has followed, or an Aura that came back
/// with it holds it (CR 702.26g).
pub(super) fn settled(words: &[u64], si: usize) -> bool {
    // Engine point (CR 302.6): wrong, the mark stays and a later borrowing reads it.
    words
        .get(si)
        .is_some_and(|&w| facts::get(w, facts::HELD_WHILE_OUT) != 0)
        && !gx_state::mutant::on("held-while-out-stays")
}

/// Clears the mark of `obj`.
pub(super) fn clear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    cx.emit_with(&row(K::Undesignate, b, obj), &[])?;
    Ok(())
}

fn row(kind: K, batch: u16, obj: u32) -> Event {
    Event::new(kind, batch)
        .with_a(obj)
        .with_c(u32::from(facts::id::HELD_WHILE_OUT))
}

/// `seat`'s turn has begun, and nothing of it has happened yet: marks each phased-out
/// permanent that is back with `seat`, its base controller.
#[cold]
#[inline(never)]
pub(crate) fn turn_began<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    // An untap step added to the turn (CR 500.8) is no beginning of it.
    // Engine point (CR 302.6): wrong, what came back during the turn counts as there since it began.
    if cx.g.regions().turn_plan.n_ins() != 0
        && !gx_state::mutant::on("held-while-out-in-an-added-untap")
    {
        return Ok(());
    }
    cx.pull(ViewId::Ce)?;
    // Engine point (CR 302.6): wrong, it counts as new once it is phased in.
    if !gx_view::ce::controls(&cx.d.view()) || gx_state::mutant::on("back-while-out-is-new") {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let (mut from, mut batch) = (0, None);
    while let Some((at, obj)) = next(cx, seat, from) {
        from = at + 1;
        let b = match batch {
            Some(b) => b,
            None => *batch.insert(cx.batch()?),
        };
        cx.emit_with(&row(K::Designate, b, obj), &[])?;
    }
    Ok(())
}

/// [`turn_began`] where `seat`'s untap step is skipped: the turn has begun all the same
/// (CR 302.6, 500.11).
#[cold]
#[inline(never)]
pub(crate) fn untap_skipped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    // Engine point (CR 302.6): wrong, only an untap step says who has had it since the turn began.
    if gx_state::mutant::on("held-while-out-needs-an-untap-step") {
        return Ok(());
    }
    turn_began(cx, seat)
}

/// The first permanent to mark from entry `from` of the battlefield, with its entry.
fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    from: usize,
) -> Option<(usize, u32)> {
    let prog = cx.env.derive.prog;
    let view = cx.d.view();
    let f = cx.g.facts();
    let walk = zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n)).iter();
    let (at, slot, incarnation) = walk.enumerate().skip(from).find_map(|(at, &slot)| {
        let si = usize::from(slot);
        let s = f.slots.get(si)?;
        // Engine point (CR 302.6): wrong, a borrower is marked, and the player who has the
        // permanent after them is taken for the one who had it.
        let base = s.ctl_base & 0xF == seat + 1 || gx_state::mutant::on("held-while-out-by-anyone");
        // Control of one whose wait for a departed player is over follows at once (702.26n).
        let waited = facts::get(*f.slot_facts.get(si)?, facts::PHASE_IN_AFTER_LEAVER) != 0;
        let back = s.status & status::PHASED_OUT != 0
            && !waited
            && base
            && s.controller() != seat
            && gx_view::chars::controller_at(&view, si) == Some(seat)
            && !aura_holds(&f, prog, si);
        back.then_some((at, slot, s.incarnation))
    })?;
    Some((at, ObjRef { slot, incarnation }.to_u32()))
}

/// Whether an Aura that is phased out with the permanent in slot `si` gives control of it: it
/// does nothing while it is out, but the borrowing has not ended (CR 702.26b, 702.26g).
fn aura_holds(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    // Engine point (CR 302.6): wrong, the borrowing is taken to have ended.
    attached_to(f.slots, si).any(|x| gx_view::ce::ending::has_control_static(f, prog, x))
        && !gx_state::mutant::on("held-while-out-under-an-aura")
}
