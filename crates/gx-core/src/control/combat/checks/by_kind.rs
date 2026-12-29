//! `gx-core::control::combat::checks::by_kind`: attackers that must be blocked by a creature of some
//! kind if able (CR 509.1c). Reads the [`be_blocked::KIND`] rows of [`Active`] for the block solver.

use gx_prog::combat::{Kind, be_blocked};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Active, check_of, matches_creature, passes};
use crate::control::combat::solver::BlockProblem;
use crate::control::combat::{Unit, combat_role, is, n_pairs, pair, row, unit};
use crate::control::{Ctx, GameStore};

impl Active {
    /// Tells `prob` which of its `blockers` obey each such requirement of its attacker `j`, the
    /// creature `a`. One that a creature blocking `a` obeys already asks for no more.
    pub(in crate::control::combat) fn kinds<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        prob: &mut BlockProblem,
        (j, a): (usize, &Unit),
        blockers: &[Option<Unit>],
    ) {
        for r in self.rows.iter().take(self.n) {
            if r.check.kind != Kind::BeBlockedRequire
                || r.check.pips[be_blocked::WHAT] != be_blocked::KIND
                || !matches_creature(r.check.scope, r.slot, r.attached, r.ctl, a)
            {
                continue;
            }
            let Some(c) = check_of(cx.env.derive.prog, r) else {
                continue;
            };
            let you = (r.ctl, r.slot);
            let obeyed = (0..n_pairs(cx.g)).any(|p| {
                let now = pair(cx.g, p).filter(|p| prob.attacker_row(j) == Some(p.attacker.into()));
                let by = now.and_then(|p| row(cx.g, p.blocker.into()));
                by.filter(|b| is(cx.g, b, combat_role::BLOCKER))
                    .and_then(|b| unit(cx, usize::from(super::ObjRef::from_u32(b.obj).slot)))
                    .is_some_and(|b| passes(cx, &c.by, &b, you))
            });
            if obeyed {
                continue;
            }
            let mut kind = 0u64;
            for (i, b) in blockers.iter().map_while(Option::as_ref).enumerate() {
                // Engine point (CR 509.1c): wrong, a creature of any kind obeys it.
                let any = gx_state::mutant::on("be-blocked-by-any-kind");
                kind |= u64::from(any || passes(cx, &c.by, b, you)) << i;
            }
            prob.must_be_blocked_by(j, kind);
        }
    }
}
