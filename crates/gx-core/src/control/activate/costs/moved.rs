//! `gx-core::control::activate::costs::moved`: a cost that moves the chosen
//! permanent (`leg::MOVE`, `leg::MOVE_EXILE`, CR 118.3, 602.2b), paid at
//! once through `act` under the activation's undo mark.

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::emit;

/// CR 118.3, 602.2b: a cost that moves the chosen permanent to its owner's
/// hand ([`leg::MOVE`], CR 400.3) or to exile ([`leg::MOVE_EXILE`], CR 406.2).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    exile: bool,
) -> Result<(), StepError> {
    let (owner, n) = {
        let r = cx.g.regions();
        (
            r.slots.get(usize::from(o.slot)).map_or(0, |s| s.owner()),
            r.n,
        )
    };
    let (to, cause) = if exile {
        (zone::exile(n), Cause::Exile)
    } else {
        (zone::hand(usize::from(owner)), Cause::Cost)
    };
    emit(
        cx,
        f,
        &Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), cause),
    )
    .map(|_| ())
}
