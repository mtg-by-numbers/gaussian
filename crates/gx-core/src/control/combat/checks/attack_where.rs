//! `gx-core::control::combat::checks::attack_where`: where a creature may be
//! sent (CR 508.1b, 508.1c, 802.3a). Reads the [`Kind::CantAttackYou`] and
//! [`Kind::CantAttackUnless`] rows of [`Active`], one defender at a time, at
//! the declaration; `ENTER_ATTACKING` never asks (CR 508.4).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_prog::combat::{Check, Kind, flags};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::{Active, Row, matches_creature, passes};
use crate::control::combat::defended::defending_of_source;
use crate::control::combat::{Unit, field, members, target_seat, ty, unit};
use crate::control::{Ctx, GameStore};

/// What an attacker is attacking (CR 508.1b): a seat, or a planeswalker or
/// battle and the seat that defends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::control::combat) enum Defending {
    /// A player seat.
    Player(u8),
    /// A planeswalker or battle: the seat that defends it (CR 506.3b, 310.9d),
    /// and whether it is a planeswalker, which a
    /// [`gx_prog::combat::Scope::AttackingYouOrYours`] tax covers (CR 508.1h),
    /// unlike a battle.
    Permanent { seat: u8, walker: bool },
}

impl Defending {
    /// The player who defends it.
    const fn seat(self) -> u8 {
        match self {
            Self::Player(seat) | Self::Permanent { seat, .. } => seat,
        }
    }
}

/// What a combatant row's attack target names (CR 508.1b): a seat, or a
/// planeswalker or battle and the seat that defends it. `None` for a target
/// that is gone (CR 506.4c) or a battle with no protector (CR 310.9d).
pub(in crate::control::combat) fn defending<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
    target: u32,
) -> Option<Defending> {
    let seat = target_seat(cx, n, target)?;
    if (target as usize) < n {
        return Some(Defending::Player(seat));
    }
    let slot = usize::from(ObjRef::from_u32(target).slot);
    let walker = unit(cx, slot).is_some_and(|w| w.types & ty::PLANESWALKER != 0);
    Some(Defending::Permanent { seat, walker })
}

impl Active {
    /// Whether some active check restricts where a creature may attack.
    #[inline]
    pub(in crate::control::combat) const fn has_attack_where(&self) -> bool {
        self.attack_where
    }

    /// The defender a planeswalker or battle unit `w` stands for, `None` for
    /// a battle with no protector (CR 310.9d).
    pub(in crate::control::combat) fn of_walker(w: &Unit) -> Option<Defending> {
        let seat = w.defending_seat()?;
        Some(Defending::Permanent {
            seat,
            walker: w.types & ty::PLANESWALKER != 0,
        })
    }

    /// Whether creature `u` may attack `d` under the active
    /// [`Kind::CantAttackYou`] and [`Kind::CantAttackUnless`] checks
    /// (CR 508.1c); a game without one pays this one test.
    pub(in crate::control::combat) fn may_attack<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        u: &Unit,
        d: Defending,
    ) -> bool {
        // Engine point (CR 508.1c): the wrong engine reads no such check.
        if !self.attack_where || gx_state::mutant::on("attack-where-ignored") {
            return true;
        }
        for i in 0..self.n {
            let Some(&row) = self.rows.get(i) else {
                continue;
            };
            let kind = row.check.kind;
            if !matches!(kind, Kind::CantAttackYou | Kind::CantAttackUnless)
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
            let hit = if kind == Kind::CantAttackYou {
                names_you(&row, d)
            } else {
                // "Unless" the defender controls one, or (`DEFENDER_CONTROLS`) "if" they do.
                controls(cx, &c, &row, d.seat())
                    == (row.check.flags & flags::DEFENDER_CONTROLS != 0)
            };
            // Engine point (CR 508.1c): the wrong engine's check names every defender.
            if hit || gx_state::mutant::on("attack-where-forbids-all") {
                return false;
            }
        }
        true
    }

    /// Whether creature `u` may attack at least one defender: a live
    /// opponent of `seat`, or a planeswalker or battle in `walkers`.
    pub(in crate::control::combat) fn has_defender<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        u: &Unit,
        seat: u8,
        walkers: &super::super::SlotSet,
    ) -> bool {
        let live = cx.live_mask();
        let seats = cx.seats().min(8);
        (0..seats).any(|s| {
            s != usize::from(seat)
                && live & (1 << s) != 0
                && self.may_attack(cx, u, Defending::Player(s as u8))
        }) || members(walkers, 0).any(|p| {
            unit(cx, p)
                .and_then(|w| Self::of_walker(&w))
                .is_some_and(|d| self.may_attack(cx, u, d))
        })
    }
}

/// Whether `d` is the source's controller, or with
/// [`flags::OR_PLANESWALKERS`] a planeswalker they control (CR 508.1c).
fn names_you(row: &Row, d: Defending) -> bool {
    match d {
        Defending::Player(s) => s == row.ctl,
        Defending::Permanent { seat, walker } => {
            walker && seat == row.ctl && row.check.flags & flags::OR_PLANESWALKERS != 0
        }
    }
}

/// Whether the defending player of attacker `a` controls as many permanents that pass the
/// check's `who` filter as it asks, with that player as "you" (CR 506.2, 509.1b,
/// [`flags::DEFENDER_CONTROLS`]). `false` for a creature that attacks nothing.
pub(super) fn defender_controls<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Check,
    row: &Row,
    a: &Unit,
) -> bool {
    let need = usize::from(c.pips[0]);
    let seat = defending_of_source(cx.g, a.obj.to_u32());
    let bf = field(cx);
    let theirs = members(&bf, 0).filter(|&p| {
        unit(cx, p)
            .is_some_and(|w| w.controller == seat && passes(cx, &c.who, &w, (seat, row.slot)))
    });
    seat != gx_prog::filter::NO_DEFENDING && theirs.take(need).count() == need
}

/// Whether `seat` controls a permanent that passes the check's `by` filter,
/// read from live characteristics with `seat` as "you" (CR 109.5, 508.1c).
fn controls<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Check,
    row: &Row,
    seat: u8,
) -> bool {
    let bf = field(cx);
    members(&bf, 0).any(|p| {
        unit(cx, p).is_some_and(|w| w.controller == seat && passes(cx, &c.by, &w, (seat, row.slot)))
    })
}
