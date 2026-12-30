//! `gx-core::control::cast::cost_x`: the announced X read by the filter of the
//! cast's cost leg (CR 107.3a, 601.2b, 601.2h): "as an additional cost,
//! sacrifice a creature with mana value X".
//!
//! X is announced with the other choices at stage `ANNOUNCE`, from 0 up to what
//! the objects that can pay the leg allow (`candidates::feasible::x`, which
//! tries the leg at each X). Stage `COSTS` pays the leg with the X the frame
//! holds: [`Ctx::costing`] puts it where the leg's filter test reads it
//! (`Ctx::cost_x`), for that stage alone. Anywhere else the leg asks only
//! whether some X lets an object pay (castability, before CR 601.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::FrameRef;
use crate::control::{Ctx, GameStore};

/// The X a cost leg's filter `f` compares with (CR 107.3a, 601.2b): the announced
/// one, or none before it (any X may pay); 0 for a filter that reads no X.
pub(super) fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    f: &gx_prog::filter::Filter,
) -> i16 {
    if f.reads_x() && !gx_state::mutant::on("cast-cost-x-unread") {
        cx.cost_x
    } else {
        0
    }
}

impl<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource> Ctx<'_, '_, J, L, G, C> {
    /// Runs `body` with the frame's announced X as the X a cost leg's filter
    /// compares with, when the cast's leg compares with one (CR 107.3a, 601.2h).
    pub(super) fn costing<R>(&mut self, f: FrameRef, body: impl FnOnce(&mut Self) -> R) -> R {
        let o = super::obj(self, f);
        let legs = super::costs::own_legs(self, f, o);
        let reads = legs.iter().flatten().any(|l| l.filter.reads_x());
        let was = self.cost_x;
        if reads {
            let x = self.x_of(f);
            self.cost_x = gx_prog::filter::x_i16(x.into());
        }
        let out = body(self);
        self.cost_x = was;
        out
    }
}
