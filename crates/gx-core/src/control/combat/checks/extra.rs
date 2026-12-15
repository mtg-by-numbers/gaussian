//! `gx-core::control::combat::checks::extra`: active [`Kind::BlockExtra`] checks
//! ("can block an additional creature", CR 509.1a). Design:
//! [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_prog::combat::Kind;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Active, matches_creature, passes};
use crate::control::combat::Unit;
use crate::control::{Ctx, GameStore};

impl Active {
    /// Whether any active check lets a creature block an additional creature.
    #[inline]
    pub(in crate::control::combat) fn has_block_extra(&self) -> bool {
        self.rows
            .iter()
            .take(self.n)
            .any(|r| r.check.kind == Kind::BlockExtra)
    }

    /// How many creatures beyond its first `u` may block (CR 509.1a): the sum of
    /// the active [`Kind::BlockExtra`] counts in scope that `u` passes.
    pub(in crate::control::combat) fn extra_blocks<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        u: &Unit,
    ) -> u16 {
        // Engine point (CR 509.1a): a blocker is never offered a second attacker.
        if gx_state::mutant::on("block-extra-ignored") {
            return 0;
        }
        let mut n = 0u16;
        for r in self.rows.iter().take(self.n) {
            if r.check.kind != Kind::BlockExtra
                || !matches_creature(r.check.scope, r.slot, r.attached, r.ctl, u)
            {
                continue;
            }
            let Some(c) = cx
                .env
                .derive
                .prog
                .combat_checks(r.card, r.face)
                .get(usize::from(r.chk))
                .copied()
            else {
                continue;
            };
            if passes(cx, &c.who, u, (r.ctl, r.slot)) {
                n = n.saturating_add(u16::from(r.check.pips[0]));
            }
        }
        n
    }
}
