//! `gx-core::control::cast::origin::rebound`: rebound's exile (CR 702.88a):
//! "If you cast this spell from your hand, exile it as it resolves. At the
//! beginning of your next upkeep, you may cast this card from exile without
//! paying its mana cost."
//!
//! "Cast from your hand" is the stack object's cast-from fact
//! (`facts::id::CAST_FROM`, the zone code + 1), which [`note`] designates as
//! the cast commits, under the cast's undo mark, for a rebound face cast
//! from a hand only. The exile itself is a replacement entry of the spell's
//! move to the graveyard as it resolves (`gx_view::repl_index::rebound`, CR
//! 616.1e: its controller orders it with every other replacement of that
//! move; not one countered or removed, CR 608.2b), and the delayed upkeep
//! trigger (`trigger::rebound`) is written naming the card the move makes in
//! exile (CR 400.7). A copy (CR 707.10) or a token was not cast from a hand.
//!
//! Cost: one program flag test per committed cast when no card has rebound
//! ([`Program::has_rebound`] false).

use gx_prog::casting::{kick, rider};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;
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

/// Whether the cast of `o` writes where it was cast from: some filter of the program asks whether
/// an object was cast (`rare::WAS_CAST`), or the face reads it (`Program::reads_cast_from`, CR
/// 601.2a, 603.4), or it may enter as a copy (CR 614.1c, 707.2): the copied card's "if you cast it"
/// rows run for the entering object, which was cast, whatever its own program reads. A token is
/// never cast; a copy of a card that is cast was (CR 707.12), and a copy put straight onto the
/// stack never gets here (CR 707.10).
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
            s.status & status::TOKEN == 0
                && !(s.status & status::COPY != 0 && gx_state::mutant::on("cast-copy-reads-uncast"))
                && (prog.rare() & gx_prog::rare::WAS_CAST != 0
                    && !gx_state::mutant::on("was-cast-not-noted")
                    || prog.reads_cast_from(s.card, s.face)
                    || prog.entry(s.card, s.face).copies().is_some())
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

/// Writes, as the cast of `o` commits, what sends the spell elsewhere than a graveyard (read by
/// `gx_view::repl_index::rebound`): `INTO_EXILE` when the instruction of the `Resolve` frame `below`
/// that cast it says "if that spell would be put into a graveyard, exile it instead"
/// (`cast_flag::INTO_EXILE`; CR 614.1a) or the permission that `seat` cast it by does
/// ([`super::permit::exiles`]), and `BUYBACK` when that cost was paid (CR 702.27a). A fact,
/// not the announced option: the replacement index looks at a slot again when a fact is written.
pub(in crate::control) fn note_leaving<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    below: u16,
    (seat, o): (u8, ObjRef),
) -> Result<(), StepError> {
    let frame = cx.frame(below);
    let by = frame.filter(|p| p.kind == crate::control::FrameKind::Resolve);
    if by.is_some_and(|p| crate::control::resolve::exiles(cx, p.at))
        || super::permit::exiles(cx, seat, o)
    {
        designate(cx, o, gx_state::facts::id::INTO_EXILE)?;
    }
    if bought_back(cx, o) {
        designate(cx, o, gx_state::facts::id::BUYBACK)?;
    }
    Ok(())
}

/// Whether the buyback cost of the live spell `o` was paid: kick bit 0 of a `rider::BUYBACK` face
/// (CR 702.27a).
fn bought_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    let prog: &dyn Program = cx.env.derive.prog;
    if !prog.has_alt_riders() {
        return false;
    }
    let slot = cx.g.regions().slots.get(usize::from(o.slot));
    slot.filter(|s| s.incarnation == o.incarnation)
        .is_some_and(|s| {
            prog.alt_rider(s.card, s.face) == rider::BUYBACK
            // The wrong engine (scoped point `BuybackIgnoresPayment`) returns one whose cost was not paid.
            && (gx_view::chars::paid_options(s) & kick::bit(0) != 0
                || gx_state::mutant::on("buyback-ignores-payment"))
        })
}

/// Writes the flag fact `id` of the spell `o`.
pub(in crate::control::cast) fn designate<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    id: u8,
) -> Result<(), StepError> {
    let ev = Event::new(K::Designate, cx.batch()?)
        .with_a(o.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(id));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
