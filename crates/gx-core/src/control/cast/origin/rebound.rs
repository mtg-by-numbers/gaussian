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

/// Whether the live stack object `o` is a face whose program reads the zone it
/// was cast from (`Program::reads_cast_from`, CR 601.2a, 603.4), not a copy or
/// a token. A face that may enter as a copy (CR 614.1c, 707.2) does too: the copied card's
/// "if you cast it" rows run for the entering object, which was cast, whatever its own program
/// reads.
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
            s.status & (status::TOKEN | status::COPY) == 0
                && (prog.reads_cast_from(s.card, s.face)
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

/// CR 614.1a: a spell cast by an instruction that says "if that spell would be put into a graveyard,
/// exile it instead" (`cast_flag::INTO_EXILE` of the `Resolve` frame `below` the cast) gets the fact
/// that `gx_view::repl_index::rebound` reads, as its cast commits.
pub(in crate::control) fn note_exile<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    below: u16,
    o: ObjRef,
) -> Result<(), StepError> {
    let Some(p) = cx
        .frame(below)
        .filter(|p| p.kind == crate::control::FrameKind::Resolve)
    else {
        return Ok(());
    };
    if !crate::control::resolve::exiles(cx, p.at) {
        return Ok(());
    }
    let bt = cx.batch()?;
    let ev = Event::new(K::Designate, bt)
        .with_a(o.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(gx_state::facts::id::INTO_EXILE));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
