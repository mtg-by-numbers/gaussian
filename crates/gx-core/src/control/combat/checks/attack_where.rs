//! `gx-core::control::combat::checks::attack_where`: where a creature may be
//! sent (CR 508.1b, 508.1c, 802.3a). Reads the [`Kind::CantAttackYou`] and
//! [`Kind::CantAttackUnless`] and [`Kind::AttackNearest`] rows of [`Active`], one defender at a time, at
//! the declaration, and those rows that say when a creature can't block; `ENTER_ATTACKING` never asks (CR 508.4).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_prog::combat::{Check, Kind, flags};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::{Active, Row, matches_creature, passes};
use crate::control::combat::{Unit, field, members, target_seat, ty, unit};
use crate::control::{Ctx, GameStore};
use crate::target::quality;

/// What an attacker is attacking (CR 508.1b): a seat, or a planeswalker or
/// battle and the seat that defends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::control::combat) enum Defending {
    /// A player seat.
    Player(u8),
    /// A planeswalker or battle: the seat that defends it (CR 506.3b, 310.9d),
    /// and whether it is a planeswalker, which a
    /// [`gx_prog::combat::Scope::AttackingYouOrYours`] tax covers (CR 508.1h),
    /// unlike a battle; and who controls it, which for a battle may be another player (CR 310.9).
    Permanent {
        seat: u8,
        walker: bool,
        ctl: u8,
        slot: u16,
    },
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
    let slot = ObjRef::from_u32(target).slot;
    let w = unit(cx, usize::from(slot));
    Some(Defending::Permanent {
        seat,
        walker: (w.as_ref()).is_some_and(|w| w.types & ty::PLANESWALKER != 0),
        ctl: w.map_or(seat, |w| w.controller),
        slot,
    })
}

impl Active {
    /// Whether some active check restricts where a creature may attack.
    #[inline]
    pub(in crate::control::combat) const fn has_attack_where(&self) -> bool {
        self.attack_where
    }

    /// What some check lets creatures attack despite: [`gx_prog::combat::attack_despite`] bits.
    #[inline]
    pub(in crate::control::combat) const fn passed_over(&self) -> u8 {
        self.passed_over
    }

    /// Whether the [`Kind::AttackDespite`] checks let `u` attack `d` despite all that keeps it from attacking (CR
    /// 302.6, 609.4, 702.3b).
    #[cold]
    #[inline(never)]
    fn despite_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        u: &Unit,
        d: Defending,
    ) -> bool {
        let mut left = crate::control::combat::attack::barred(cx, u);
        for row in self.rows.iter().take(self.n) {
            let what = row.check.pips[gx_prog::combat::attack_despite::WHAT];
            if row.check.kind != Kind::AttackDespite
                || left & what == 0
                || !matches_creature(row.check.scope, row.slot, row.attached, row.ctl, u)
            {
                continue;
            }
            let Some(c) = super::effect_block::check_of(cx.env.derive.prog, row) else {
                continue;
            };
            // Engine point (CR 508.1b): wrong, it names every defender.
            let named = c.by.is_any()
                || gx_state::mutant::on("attack-despite-at-anyone")
                || match d {
                    Defending::Player(s) => controls(cx, &c, row, s),
                    Defending::Permanent { walker, ctl, .. } => {
                        walker
                            && row.check.flags & flags::OR_PLANESWALKERS != 0
                            && controls(cx, &c, row, ctl)
                    }
                };
            if named && passes(cx, &c.who, u, (row.ctl, row.slot)) {
                left &= !what;
            }
        }
        left == 0
    }

    /// The defender a planeswalker or battle unit `w` stands for, `None` for
    /// a battle with no protector (CR 310.9d).
    pub(in crate::control::combat) fn of_walker(w: &Unit) -> Option<Defending> {
        let seat = w.defending_seat()?;
        Some(Defending::Permanent {
            seat,
            walker: w.types & ty::PLANESWALKER != 0,
            ctl: w.controller,
            slot: w.obj.slot,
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
        if self.passed_over != 0 && !self.despite_all(cx, u, d) {
            return false;
        }
        for i in 0..self.n {
            let Some(&row) = self.rows.get(i) else {
                continue;
            };
            if !row_allows_attack(cx, row, u, d) {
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

/// Whether the [`Kind::CantAttackYou`] check `c` of `row` keeps a creature from attacking `d` (CR 508.1c).
#[cold]
#[inline(never)]
fn keeps_from_you<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Check,
    row: &Row,
    d: Defending,
) -> bool {
    let owner = row.check.flags & flags::OWNER != 0;
    let you = (cx.g.regions().slots)
        .get(usize::from(row.slot))
        .map(gx_state::store::d01_store_identity_zones::Slot::owner);
    match d {
        // Some of the permanents only, which the check names itself.
        // Engine point (CR 508.1c): wrong, a ban on some of them is one on all.
        _ if c.by.is_any() || gx_state::mutant::on("attack-ban-on-some-is-on-all") => {
            names_you(row, you.filter(|_| owner).unwrap_or(row.ctl), d)
        }
        Defending::Permanent { slot, .. } => {
            unit(cx, slot.into()).is_some_and(|w| passes(cx, &c.by, &w, (row.ctl, row.slot)))
        }
        Defending::Player(_) => false,
    }
}

/// Whether the [`Kind::AttackNearest`] check of `row` keeps a creature of `seat`'s from attacking `d`: it is neither
/// the living opponent who sits nearest on the chosen side nor a planeswalker of theirs (CR 508.1c, 607.2d). With
/// nothing chosen for the abilities its source has now it keeps nothing (CR 607.5a).
#[cold]
#[inline(never)]
fn passed_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: &Row,
    seat: u8,
    d: Defending,
) -> bool {
    let Some(side) = crate::chosen::word_now(cx.g, usize::from(row.slot)) else {
        return false;
    };
    let (n, live) = (cx.seats().min(8), cx.live_mask());
    // Engine point (CR 607.2d): wrong, it is always the player on the left.
    let step = if side == 0 || gx_state::mutant::on("nearest-is-always-left") {
        1
    } else {
        n - 1
    };
    let sat = |i: usize| (usize::from(seat) + i * step) % n;
    // CR 800.4a: a player who has left is passed. Engine point: wrong, the seat beside is the only one.
    let there = |s: &usize| live & (1 << s) != 0 || gx_state::mutant::on("nearest-may-have-left");
    let nearest = (1..n).map(sat).find(there);
    match d {
        Defending::Player(s) => nearest != Some(usize::from(s)),
        // Engine point (CR 802.3a): wrong, no planeswalker may be attacked.
        Defending::Permanent { seat, walker, .. } => {
            !walker
                || nearest != Some(usize::from(seat))
                || gx_state::mutant::on("nearest-without-planeswalkers")
        }
    }
}

/// Whether `d` is the player `you`, the source's controller or with [`flags::OWNER`] its owner, or
/// with [`flags::OR_PLANESWALKERS`] a planeswalker they control (CR 108.3, 508.1c). With
/// [`flags::PERMANENTS`] it is not the player but any permanent they control, a battle that another
/// player protects too (CR 310.9).
fn names_you(row: &Row, you: u8, d: Defending) -> bool {
    let permanents = row.check.flags & flags::PERMANENTS != 0;
    match d {
        Defending::Player(s) => s == you && !permanents,
        // Engine point (CR 310.9): wrong, a battle is its protector's.
        Defending::Permanent { seat, ctl, .. } if permanents => {
            you == match gx_state::mutant::on("attack-ban-on-battles-by-protector") {
                true => seat,
                false => ctl,
            }
        }
        Defending::Permanent { seat, walker, .. } => {
            walker && seat == you && row.check.flags & flags::OR_PLANESWALKERS != 0
        }
    }
}

/// Whether creature `b` can't block at all by the "unless" check of `row`: the attacking player,
/// whose turn it is (CR 506.2), is not what it asks (CR 509.1b).
#[cold]
#[inline(never)]
pub(super) fn bars_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: &Row,
    b: &Unit,
) -> bool {
    if !row.of_blockers() || !matches_creature(row.check.scope, row.slot, row.attached, row.ctl, b)
    {
        return false;
    }
    let Some(c) = super::check_of(cx.env.derive.prog, row) else {
        return false;
    };
    let attacker = cx.g.regions().turn_plan.active;
    passes(cx, &c.who, b, (row.ctl, row.slot)) && !controls(cx, &c, row, attacker)
}

/// Whether the check of `row` has creatures attack a player who is what it asks (CR 508.1d).
pub(super) fn one_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    row: &Row,
) -> bool {
    // Engine point (CR 508.1d): wrong, nobody has to attack one of several players.
    row.check.kind == Kind::AttackHostController
        && super::check_of(cx.env.derive.prog, row).is_some_and(|c| c.asks_player())
        && !gx_state::mutant::on("attack-one-of-unread")
}

/// The players that the check of `row`, which asks what a player is, names (CR 508.1d), a bit for each.
#[cold]
#[inline(never)]
pub(super) fn who_are<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: &Row,
) -> u8 {
    let Some(c) = super::check_of(cx.env.derive.prog, row) else {
        return 0;
    };
    let live = cx.live_mask();
    (0..8u8)
        .filter(|&s| live >> s & 1 != 0 && s != row.ctl && controls(cx, &c, row, s))
        .fold(0, |m, s| m | 1 << s)
}

/// Whether attack-where check `row` allows creature `u` to attack defender `d` (CR 508.1c).
fn row_allows_attack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: Row,
    u: &Unit,
    d: Defending,
) -> bool {
    let kind = row.check.kind;
    if kind == Kind::MaxAttackersOnPermanent {
        return !max_attackers_on_perm_full(cx, row, u, d);
    }
    if !matches!(
        kind,
        Kind::CantAttackYou | Kind::CantAttackUnless | Kind::AttackNearest
    ) || kind == Kind::CantAttackUnless && row.of_blockers()
        || !matches_creature(row.check.scope, row.slot, row.attached, row.ctl, u)
    {
        return true;
    }
    let prog = cx.env.derive.prog;
    let Some(c) = super::effect_block::check_of(prog, &row) else {
        return true;
    };
    if !passes(cx, &c.who, u, (row.ctl, row.slot)) {
        return true;
    }
    // CR 508.1b: the check is about the player, and `d` is a planeswalker or a battle.
    if kind == Kind::CantAttackUnless
        && row.check.flags & flags::PLAYER_ONLY != 0
        && !matches!(d, Defending::Player(_))
        // Engine point (CR 508.1c): wrong, a planeswalker of that player is barred too.
        && !gx_state::mutant::on("attacked-player-bars-their-planeswalkers")
    {
        return true;
    }
    let hit = if kind == Kind::AttackNearest {
        passed_by(cx, &row, u.controller, d)
    } else if kind == Kind::CantAttackYou {
        keeps_from_you(cx, &c, &row, d)
    } else {
        // "Unless" the defender controls one, or (`DEFENDER_CONTROLS`) "if" they do.
        controls(cx, &c, &row, d.seat()) == (row.check.flags & flags::DEFENDER_CONTROLS != 0)
    };
    // Engine point (CR 508.1c): the wrong engine's check names every defender.
    !(hit || gx_state::mutant::on("attack-where-forbids-all"))
}

/// Whether `d` is a permanent already at its `MaxAttackersOnPermanent` cap (CR 508.1c).
fn max_attackers_on_perm_full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: Row,
    u: &Unit,
    d: Defending,
) -> bool {
    let Defending::Permanent { slot, .. } = d else {
        return false;
    };
    if gx_state::mutant::on("max-attackers-on-perm-unread") {
        return false;
    }
    let Some(w) = unit(cx, usize::from(slot)) else {
        return false;
    };
    if !matches_creature(row.check.scope, row.slot, row.attached, row.ctl, &w) {
        return false;
    }
    let Some(c) = super::effect_block::check_of(cx.env.derive.prog, &row) else {
        return false;
    };
    if !passes(cx, &c.who, &w, (row.ctl, row.slot)) {
        return false;
    }
    let target = w.obj.to_u32();
    let cur =
        cx.g.regions()
            .combatants
            .iter()
            .filter(|a| a.obj != 0 && a.target == target && a.obj != u.obj.to_u32())
            .count();
    cur >= usize::from(row.check.pips[0])
}

/// Whether `seat` is what the check's `by` asks of a player, or controls a permanent that passes it,
/// read from live characteristics with `seat` as "you" (CR 109.5, 508.1c).
pub(super) fn controls<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Check,
    row: &Row,
    seat: u8,
) -> bool {
    if c.asks_player() {
        let src =
            cx.g.regions()
                .slots
                .get(usize::from(row.slot))
                .map_or(0, |s| {
                    ObjRef {
                        slot: row.slot,
                        incarnation: s.incarnation,
                    }
                    .to_u32()
                });
        // The declaration pulled `chars` already, so this read cannot fail.
        return quality::holds(cx, &c.by, seat, (row.ctl, src, src), None, false).unwrap_or(false);
    }
    let bf = field(cx);
    members(&bf, 0).any(|p| {
        unit(cx, p).is_some_and(|w| w.controller == seat && passes(cx, &c.by, &w, (seat, row.slot)))
    })
}
