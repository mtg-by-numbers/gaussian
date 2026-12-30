//! `gx-core::control::cast::noted`: what was so as a spell became cast and is kept with it: whether its player
//! showed a card of some kind or had a permanent of that kind (CR 601.2i, 608.2h).
//!
//! The optional cost of such a face has a number beside it (`Program::cast_extra`), 1 while the condition
//! holds. It is read once, all costs paid, and kept as [`kick::NOTED`] beside the bit that says the cost was
//! paid: what asks whether either is so asks for any of the two (`cond::KICKED`). The permanent the spell
//! becomes has both (CR 400.7), and a copy only the cost ([`uncast`], CR 707.10).
//!
//! Cost: one test of the program's side tables a cast.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::kick;
use gx_prog::side;
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{Ctx, GameStore, StepError};
use super::affinity;

/// The row that gives the spell `o` the optional costs `paid`.
fn row(o: ObjRef, paid: u16) -> Event {
    Event::new(K::StackWord, 0)
        .with_a(o.to_u32())
        .with_b(u32::from(paid))
        .with_c(stack_word::c(stack_word::FLAGS, 0, 1))
}

/// Notes for the spell `o`, cast by `seat`, whether what its face asks about is so.
#[inline]
pub(super) fn write<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat): (ObjRef, u8),
) -> Result<(), StepError> {
    match cx.env.derive.prog.side_flags() & side::flag(side::CAST_EXTRA) {
        0 => Ok(()),
        _ => read(cx, (o, seat)),
    }
}

/// [`write`] in a program that has numbers beside its casting records.
#[cold]
#[inline(never)]
fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat): (ObjRef, u8),
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let at = cx.g.regions().slots.get(usize::from(o.slot));
    let Some((face, paid)) = at.map(|s| ((s.card, s.face), s.cast_flags & kick::MASK)) else {
        return Ok(());
    };
    let Some(rec) = affinity::noted(prog, face) else {
        return Ok(());
    };
    // Engine point (CR 601.2i, wrong): only the cost is remembered.
    if gx_state::mutant::on("as-cast-not-noted") || !affinity::holds(cx, (seat, o.slot), face, rec)?
    {
        return Ok(());
    }
    let mut ev = row(o, paid | kick::NOTED);
    ev.batch = cx.batch()?;
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The row that takes the note from `copy`, a copy of a spell of face `face` with the optional costs `paid`
/// (CR 707.10); `None` for one that has none.
pub(crate) fn uncast(
    prog: &dyn Program,
    face: (u16, u8),
    paid: u16,
    copy: ObjRef,
) -> Option<Event> {
    // Engine point (CR 707.10, wrong): it has what was so as the original was cast.
    let noted = paid & kick::NOTED != 0 && !gx_state::mutant::on("copy-keeps-the-note");
    let own = noted && affinity::noted(prog, face).is_some();
    own.then(|| row(copy, paid & kick::MASK & !kick::NOTED))
}
