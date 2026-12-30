//! `gx-core::control::combat::checks::extra`: active [`Kind::BlockExtra`]
//! (CR 509.1a) and [`Kind::MinBlockers`] (CR 509.1b, 702.111a) checks. Design:
//! [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_prog::combat::{Kind, despite};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer as _;

use super::{Active, matches_creature, passes};
use crate::control::combat::{Unit, kw};
use crate::control::{Ctx, GameStore};

/// Engine point (CR 609.4): wrong, a check that passes over one evasion ability passes over them all.
#[cold]
fn every_bar() -> bool {
    gx_state::mutant::on("despite-lifts-every-bar")
}

/// How many creatures the defending player of attacker `a` controls (CR 508.5, 509.1b), able to block or not.
fn every_creature_against<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
) -> u16 {
    use gx_state::zone;
    // Of a planeswalker that is attacked, its controller.
    let seat = crate::control::combat::defended::defending_of_source(cx.g, a.obj.to_u32());
    let r = cx.g.regions();
    let v = cx.d.view();
    let theirs = |&&s: &&u16| {
        gx_view::chars::get(&v, usize::from(s)).is_some_and(|e| {
            e.controller() == seat && gx_view::chars::types(&e) & super::super::ty::CREATURE != 0
        })
    };
    // Engine point (CR 509.1b): wrong, only the creatures that aren't tapped have to.
    let idle = gx_state::mutant::on("blocked-only-by-all-untapped");
    let left_out = zone::status::PHASED_OUT | if idle { zone::status::TAPPED } else { 0 };
    let counts =
        |&&s: &&u16| (r.slots.get(usize::from(s))).is_some_and(|s| s.status & left_out == 0);
    let of = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    of.iter().filter(theirs).filter(counts).count() as u16
}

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

    /// Whether any active check passes over an evasion ability (CR 609.4).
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
        self.despites(cx, (a, b), |p| {
            if p[despite::WHAT] == despite::NO_WALK || every_bar() {
                walk((p[despite::EVERY] == 0 && !every_bar()).then_some(p[despite::WALK]));
            }
        });
    }

    /// Whether shadow lets `b` block `a`, which has it, under the [`Kind::Despite`] checks that say so
    /// (CR 609.4, 702.28b): `None` if none covers `b`. Each permission is read by itself: with "as
    /// though it had shadow" `b` may block, with "as though they didn't" only if `b` has none.
    #[cold]
    #[inline(never)]
    pub(in crate::control::combat) fn shadow_block<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (a, b): (&Unit, &Unit),
    ) -> Option<bool> {
        // Engine point (CR 702.28b): wrong, "as though they didn't have it" is "as though it had it".
        let one = gx_state::mutant::on("no-shadow-read-as-own-shadow");
        let mut may = None;
        self.despites(cx, (a, b), |p| {
            let ok = match p[despite::WHAT] {
                despite::HAS_SHADOW => true,
                despite::NO_SHADOW => one || !b.any(kw::SHADOW),
                _ if every_bar() => true,
                _ => return,
            };
            may = Some(may.unwrap_or(false) || ok);
        });
        may
    }

    /// Whether `b` may block although it is tapped (CR 509.1a, 609.4).
    pub(in crate::control::combat) fn blocks_tapped<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        b: &Unit,
    ) -> bool {
        let mut may = false;
        if self.despite {
            self.despites(cx, (b, b), |p| may |= p[despite::WHAT] == despite::UNTAPPED);
        }
        may
    }

    /// Calls `each` with the pips of each [`Kind::Despite`] check that covers `b` as it would block `a`.
    fn despites<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (a, b): (&Unit, &Unit),
        mut each: impl FnMut(&gx_prog::spell::Pips),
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
                each(&r.check.pips);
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
                min = min.max(match r.check.pips[0] {
                    gx_prog::combat::ANY_NUMBER => every_creature_against(cx, a),
                    n => u16::from(n),
                });
            }
        }
        min
    }
}
