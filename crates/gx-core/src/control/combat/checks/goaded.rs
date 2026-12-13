//! `gx-core::control::combat::checks::goaded`: who goads a creature by a static
//! "is goaded" (CR 701.15b), read from the [`Kind::GoadedBySource`] rows of
//! [`Active`]. The goader is the controller of the source now, so control of
//! an Aura or Equipment moves it and the goad ends with the static.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_prog::combat::Kind;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Active, matches_creature, passes};
use crate::control::combat::Unit;
use crate::control::{Ctx, GameStore};

impl Active {
    /// Whether some active check is a [`Kind::GoadedBySource`].
    #[inline]
    pub(in crate::control::combat) const fn goaded(&self) -> bool {
        self.goaded
    }

    /// For each seat, how many active [`Kind::GoadedBySource`] rows of that seat's
    /// permanents goad `u`; all zero, and no row read, in a game with none.
    pub(in crate::control::combat) fn static_goads<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        u: &Unit,
    ) -> [u8; 8] {
        let mut seats = [0u8; 8];
        if !self.goaded {
            return seats;
        }
        for i in 0..self.n {
            let Some(&row) = self.rows.get(i) else {
                continue;
            };
            if row.check.kind != Kind::GoadedBySource
                || !matches_creature(row.check.scope, row.slot, row.attached, row.ctl, u)
            {
                continue;
            }
            let prog = cx.env.derive.prog;
            let Some(&c) = prog
                .combat_checks(row.card, row.face)
                .get(usize::from(row.chk))
            else {
                continue;
            };
            if !passes(cx, &c.who, u, (row.ctl, row.slot)) {
                continue;
            }
            // Engine point (CR 701.15b): the wrong engine names the controller of
            // the object the source is attached to as the goader, not the source's.
            let goader = if gx_state::mutant::on("static-goad-avoids-host-controller") {
                row.host_ctl
            } else {
                row.ctl
            };
            if let Some(n) = seats.get_mut(usize::from(goader)) {
                *n = n.saturating_add(1);
            }
        }
        seats
    }
}
