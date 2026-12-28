//! `gx-core::control::combat::checks::extra`: active [`Kind::BlockExtra`]
//! (CR 509.1a) and [`Kind::MinBlockers`] (CR 509.1b, 702.111a) checks. Design:
//! [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_prog::combat::{Kind, despite};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Active, matches_creature, passes};
use crate::control::combat::{Unit, kw};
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
            // CR 611.2a: a check of a static, or one an effect made.
            let Some(c) = super::check_of(cx.env.derive.prog, r) else {
                continue;
            };
            if passes(cx, &c.who, u, (r.ctl, r.slot)) {
                n = n.saturating_add(match r.check.pips[0] {
                    gx_prog::combat::ANY_NUMBER => u16::MAX,
                    k => u16::from(k),
                });
            }
        }
        n
    }

    /// Whether any active check passes over landwalk (CR 609.4).
    #[inline]
    pub(in crate::control::combat) const fn has_despite(&self) -> bool {
        self.despite
    }

    /// Calls `walk` with each landwalk byte, `None` for every kind, that `b` passes over when it would
    /// block `a`: those of the [`Kind::Despite`] checks that cover `b` (CR 509.1b, 609.4).
    pub(in crate::control::combat) fn passed_walks<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (a, b): (&Unit, &Unit),
        mut walk: impl FnMut(Option<u8>),
    ) {
        // Engine point (CR 509.1b): wrong, the creatures of the rule are read as the attackers.
        let attackers = gx_state::mutant::on("despite-read-on-the-attacker");
        let on = if attackers { a } else { b };
        for r in self.rows.iter().take(self.n) {
            if r.check.kind == Kind::Despite
                && matches_creature(r.check.scope, r.slot, r.attached, r.ctl, on)
                && super::check_of(cx.env.derive.prog, r)
                    .is_some_and(|c| passes(cx, &c.who, on, (r.ctl, r.slot)))
            {
                let every = r.check.pips[despite::EVERY] != 0;
                walk((!every).then_some(r.check.pips[despite::WALK]));
            }
        }
    }

    /// Whether `u` assigns its combat damage as though it weren't blocked
    /// ([`Kind::AssignAsUnblocked`]; CR 510.1c, 609.4): `None` no, else whether its controller
    /// may decline.
    pub(in crate::control::combat) fn assigns_as_unblocked<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        u: &Unit,
    ) -> Option<bool> {
        let mut may = None;
        for r in self.rows.iter().take(self.n) {
            if r.check.kind == Kind::AssignAsUnblocked
                && matches_creature(r.check.scope, r.slot, r.attached, r.ctl, u)
                && super::check_of(cx.env.derive.prog, r)
                    .is_some_and(|c| passes(cx, &c.who, u, (r.ctl, r.slot)))
            {
                may = Some(may.unwrap_or(true) && r.check.pips[0] == 0);
            }
        }
        may
    }

    /// Minimum blockers required for attacker `a` (CR 509.1b, 702.111b): `0`
    /// unrestricted, `2` for menace, or max across menace and [`Kind::MinBlockers`].
    #[inline]
    pub(in crate::control::combat) fn min_blockers_of<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        a: &Unit,
    ) -> u16 {
        let min = if a.any(kw::MENACE) { 2 } else { 0 };
        if !self.min_blockers {
            return min;
        }
        self.min_blockers_slow(cx, a, min)
    }

    #[cold]
    #[inline(never)]
    fn min_blockers_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        a: &Unit,
        mut min: u16,
    ) -> u16 {
        for r in self.rows.iter().take(self.n) {
            if r.check.kind == Kind::MinBlockers
                && r.check.pips[0] >= 2
                && matches_creature(r.check.scope, r.slot, r.attached, r.ctl, a)
                && let Some(c) = cx
                    .env
                    .derive
                    .prog
                    .combat_checks(r.card, r.face)
                    .get(usize::from(r.chk))
                    .copied()
                && passes(cx, &c.who, a, (r.ctl, r.slot))
            {
                min = min.max(u16::from(r.check.pips[0]));
            }
        }
        min
    }
}
