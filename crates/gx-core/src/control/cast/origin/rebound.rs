//! `gx-core::control::cast::origin::rebound`: rebound's exile (CR 702.88a):
//! "If you cast this spell from your hand, exile it as it resolves. At the
//! beginning of your next upkeep, you may cast this card from exile without
//! paying its mana cost."
//!
//! "Cast from your hand" is the stack object's cast-from fact
//! (`facts::id::CAST_FROM`, the zone code + 1), which [`note`] designates as
//! the cast commits, under the cast's undo mark, for a rebound face cast
//! from a hand only. [`leave`] is the resolution's destination: a rebound
//! spell that resolved (not one countered or removed, CR 608.2b) with that
//! fact goes to exile instead of its owner's graveyard, and the delayed
//! upkeep trigger (`trigger::rebound`) is written naming the card the move
//! makes there (CR 400.7). Like flashback's exile (`origin::leave_to_slot`)
//! the spell's way of being cast picks its destination, so no replacement
//! choice is posed. A copy (CR 707.10) or a token was not cast from a hand.
//!
//! Cost: one program flag test per committed cast and per resolved spell
//! when no card has rebound ([`Program::has_rebound`] false).

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::Program;

use crate::control::{Ctx, GameStore, StepError};
use crate::exec::zone_code;

/// Whether the live stack object `o` is a rebound face that was cast, not a
/// copy or a token (CR 702.88a, 707.10).
fn rebound<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    let prog: &dyn Program = cx.env.derive.prog;
    if !prog.has_rebound() {
        return false;
    }
    let r = cx.g.regions();
    r.slots
        .get(usize::from(o.slot))
        .filter(|s| s.incarnation == o.incarnation)
        .is_some_and(|s| {
            s.status & (status::TOKEN | status::COPY) == 0 && prog.rebound(s.card, s.face)
        })
}

/// Whether the live stack object `o` is a face whose program reads the zone it
/// was cast from (`Program::reads_cast_from`, CR 601.2a, 603.4), not a copy or
/// a token.
fn reads_cast_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    let prog: &dyn Program = cx.env.derive.prog;
    let r = cx.g.regions();
    r.slots
        .get(usize::from(o.slot))
        .filter(|s| s.incarnation == o.incarnation)
        .is_some_and(|s| {
            s.status & (status::TOKEN | status::COPY) == 0 && prog.reads_cast_from(s.card, s.face)
        })
}

/// CR 702.88a, 601.2a: as the cast of `o` (the `Cast` frame's bytes at `at`)
/// commits, a rebound face cast from a hand, and a face whose program reads
/// where it was cast from, gets the cast-from fact its resolution or its
/// triggers read. Returns the frame's cast-from zone code.
pub(in crate::control) fn note<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    o: ObjRef,
) -> Result<u8, StepError> {
    let from = cx.read(at + super::super::FROM, 1) as u8;
    if (from != zone_code::HAND || !rebound(cx, o)) && !reads_cast_from(cx, o) {
        return Ok(from);
    }
    let bt = cx.batch()?;
    let ev = Event::new(K::Designate, bt)
        .with_a(o.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(gx_state::facts::id::CAST_FROM) | (u32::from(from + 1) << 8));
    cx.emit_with(&ev, &[])?;
    Ok(from)
}

/// CR 702.88a: where spell `o`, leaving the stack for `dest`, goes instead:
/// exile, with its delayed upkeep trigger written, when it `resolved` and was
/// cast from its owner's hand; `dest` otherwise.
pub(in crate::control) fn leave<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    resolved: bool,
    dest: u8,
) -> Result<u8, StepError> {
    if !resolved || !rebound(cx, o) {
        return Ok(dest);
    }
    let w = crate::facts::of(cx.g, None, o.to_u32());
    let from_hand =
        gx_state::facts::get(w, gx_state::facts::ZONE) == u64::from(zone_code::HAND + 1);
    // The wrong engine (scoped point `ReboundIgnoresCastZone`) exiles a
    // rebound spell cast from any zone.
    if !from_hand && !gx_state::mutant::on("rebound-ignores-cast-zone") {
        return Ok(dest);
    }
    // CR 603.7f: the delayed trigger is controlled by the controller of the
    // object with the static replacement at the time it applies. Engine point:
    // gives the delayed trigger to the active player instead.
    let controller = if gx_state::mutant::on("rebound-delayed-controller-active") {
        cx.g.regions().turn_plan.active
    } else {
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map_or(0, |s| s.controller())
    };
    // CR 400.7: the card the move to exile makes.
    let named = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    let rec = crate::trigger::rebound::record(controller, named.to_u32());
    let batch = cx.batch()?;
    crate::trigger::delay::<J, L, G>(cx.g, cx.d, cx.log, &rec, batch)
        .map_err(crate::trigger::step_error)?;
    Ok(zone::exile(cx.layout_seats()))
}
