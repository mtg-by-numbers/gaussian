//! `gx-core::control::cast` where a spell is cast from and where it goes (CR 601.2a, 601.2b, 118.9, 608.2n).
//!
//! A stub, called from three lines of the shared casting: [`list`] offers
//! no cast, [`wants_announce`] and [`announce`] add nothing to the announce
//! stage, and [`leave_to`] names no other zone for a spell leaving the
//! stack for its owner's graveyard. The w11-casting brief fills this file
//! alone, from `Program::casting` (when `Program::has_casting`).
//!
//! Cost: none; each is a call that returns at once.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::Spell;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError};
use crate::legal::Sink;

/// Appends `seat`'s casts by another way or from another zone, as
/// `class::CAST` codes, after the printed casts of `cast::list`: none yet.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    let _ = (cx, seat, sink);
}

/// Whether the cast of `o` has a choice of way to announce (CR 601.2b), so
/// the frame passes the announce stage even for a spell with no mode and no
/// X: false yet.
pub(super) fn wants_announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    let _ = (cx, o);
    false
}

/// The announce stage's own work for the cast frame `f` of spell `o`
/// (CR 601.2b): `Some(flow)` when it poses a decision or waits, `None` to
/// go on as the printed cast does. None yet.
pub(super) fn announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    let _ = (cx, f, o, spell);
    Ok(None)
}

/// The zone spell `o` leaves the stack for instead of its owner's
/// graveyard (CR 608.2n), when the way it was cast says so: none yet.
pub(crate) fn leave_to<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Option<u8> {
    let _ = (cx, o);
    None
}
