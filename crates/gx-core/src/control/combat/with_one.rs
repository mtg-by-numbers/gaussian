//! `gx-core::control::combat::with_one`: a player who attacks with at least one creature each combat if able
//! (CR 508.1d, [`kind::ATTACKS_WITH_ONE`]).
//!
//! That is a requirement of the player, not of a creature: any one attack obeys it, or any one attack on the
//! rule's controller and their planeswalkers. So the declaration is judged as a whole
//! ([`super::company`]), beside what each creature is required to do by itself. A creature may attack where it
//! obeys fewer requirements of its own if that obeys more of its player's.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) ("Company"). A program without a rule that
//! binds another player than its controller asks one flag.

use gx_prog::player_rule::kind;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer;

use super::attack::Scan;
use super::checks::Defending;
use super::require::Pref;
use super::{SlotSet, TARGET_OBJ, Unit, members, ty};
use crate::control::{Ctx, GameStore, player_rules};

/// The most players there are.
pub(super) const SEATS: usize = 8;
/// The place of an attack on nobody that a rule names.
pub(super) const NOBODYS: u8 = SEATS as u8;

/// How many rules the attacking player obeys with an attack.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct WithOne {
    /// On anybody.
    anybody: u8,
    /// On that player or a planeswalker of theirs.
    on: [u8; SEATS],
}

/// What a creature gives up of its own requirements to attack each player or a planeswalker of theirs for
/// free ([`NEVER`]: it can't).
pub(super) type Losses = [u8; SEATS];
const NEVER: u8 = u8::MAX;
pub(super) const NOWHERE: Losses = [NEVER; SEATS];

impl WithOne {
    /// The rules that bind `seat` now. The caller pulled `chars`.
    #[inline]
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Self {
        // Engine point (CR 508.1d): wrong, nobody has to attack.
        if cx.env.derive.prog.rare() & gx_prog::rare::WIDE_RULE == 0
            || gx_state::mutant::on("attack-with-one-unread")
        {
            return Self::default();
        }
        Self::read(cx, seat)
    }

    #[cold]
    #[inline(never)]
    fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Self {
        let mut out = Self::default();
        let v = cx.d.view();
        let want = |k| k == kind::ATTACKS_WITH_ONE;
        player_rules::each_from(cx.env.derive.prog, cx.g, &v, seat, want, |r, at| {
            // Engine point (CR 508.1d): wrong, an attack on anybody obeys every such rule.
            let to = if r.n == 0 || gx_state::mutant::on("attack-with-one-anybody") {
                Some(&mut out.anybody)
            } else {
                player_rules::whose(&v, seat, at).and_then(|s| out.on.get_mut(usize::from(s)))
            };
            if let Some(n) = to {
                *n = n.saturating_add(1);
            }
        });
        out
    }

    /// Whether there is such a rule.
    #[inline]
    pub(super) fn any(&self) -> bool {
        *self != Self::default()
    }

    /// Whether a creature may obey fewer of its own requirements for one of its player's.
    pub(super) fn weighs(&self) -> bool {
        // Engine point (CR 508.1d): wrong, a creature's own requirements come first.
        self.any() && !gx_state::mutant::on("attack-with-one-own-first")
    }

    /// The players whom a rule names.
    pub(super) fn named(&self) -> impl Iterator<Item = u8> + '_ {
        (0u8..).zip(&self.on).filter(|x| *x.1 > 0).map(|x| x.0)
    }

    /// The player that an attack on `t` (a seat, or [`TARGET_OBJ`] and a slot) is on, if a rule names them.
    pub(super) fn place<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        t: u32,
    ) -> u8 {
        let on = if self.named().next().is_none() {
            None
        } else if t < TARGET_OBJ {
            u8::try_from(t).ok()
        } else {
            super::unit(cx, (t - TARGET_OBJ) as usize)
                .filter(|w| w.types & ty::PLANESWALKER != 0)
                .map(|w| w.controller)
        };
        on.filter(|&s| self.named().any(|n| n == s))
            .unwrap_or(NOBODYS)
    }

    /// What `u` gives up of the `best` requirements of its own, that `p` counts, to attack each player whom a
    /// rule names.
    pub(super) fn losses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        scan: &Scan,
        u: &Unit,
        (best, p): (u8, Option<&Pref>),
    ) -> Losses {
        let mut out = NOWHERE;
        let live = cx.live_mask();
        let mut to = |cx: &mut Ctx<'_, '_, J, L, G, C>, s: u8, d: Defending, t: u32| {
            if scan.active.may_attack(cx, u, d)
                && scan.active.attack_cost(cx, u, d).free()
                && let Some(x) = out.get_mut(usize::from(s))
            {
                *x = (*x).min(best.saturating_sub(p.map_or(0, |p| p.obeyed(t))));
            }
        };
        for s in self
            .named()
            .filter(|&s| s != scan.seat && live & (1 << s) != 0)
        {
            to(cx, s, Defending::Player(s), s.into());
        }
        for slot in members(&scan.walkers, 0) {
            let t = TARGET_OBJ + slot as u32;
            let s = self.place(cx, t);
            if s != NOBODYS {
                to(
                    cx,
                    s,
                    Defending::Permanent {
                        seat: s,
                        walker: true,
                        ctl: s,
                        slot: slot as u16,
                    },
                    t,
                );
            }
        }
        out
    }

    /// The rules obeyed if there is an attack (`some`) and those on the players in `on` are attacked.
    pub(super) fn obeyed(&self, some: bool, on: u8) -> i32 {
        let named = (self.named()).filter(|s| on >> s & 1 != 0);
        let n: i32 = named.map(|s| self.count(s)).sum();
        n + if some { i32::from(self.anybody) } else { 0 }
    }

    fn count(&self, s: u8) -> i32 {
        self.on.get(usize::from(s)).copied().map_or(0, i32::from)
    }

    /// The most that the creatures `who` add on top of their own requirements, if they attack beside others
    /// that attack the players in `on`: each may go to one more of the players a rule names, for its loss.
    pub(super) fn gain(&self, who: &SlotSet, on: u8, losses: &[Losses]) -> i32 {
        const SETS: usize = 1 << SEATS;
        if self.named().all(|s| on >> s & 1 != 0) {
            return 0;
        }
        // The most for each set of players that the creatures so far attack.
        let mut most = [i32::MIN; SETS];
        most[0] = 0;
        for l in members(who, 0).filter_map(|c| losses.get(c)) {
            for set in (0..SETS).rev() {
                let Some(had) = most.get(set).copied().filter(|&v| v >= 0) else {
                    continue;
                };
                for s in self.named().filter(|s| (on | set as u8) >> s & 1 == 0) {
                    let lost = l.get(usize::from(s)).copied().unwrap_or(NEVER);
                    if lost != NEVER
                        && let Some(to) = most.get_mut(set | 1 << s)
                    {
                        *to = (*to).max(had + self.count(s) - i32::from(lost));
                    }
                }
            }
        }
        most.into_iter().max().unwrap_or(0)
    }

    #[cfg(test)]
    pub(super) const fn made(anybody: u8, on: [u8; SEATS]) -> Self {
        Self { anybody, on }
    }
}
