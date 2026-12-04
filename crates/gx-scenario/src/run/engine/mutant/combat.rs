//! `gx-scenario::run::engine::mutant::combat`: the combat mutations
//! (506 to 511, 10-combat). Each emulates one wrong combat engine around a
//! verb: a declaration read as another, or the store edited after the verb
//! outside `emit`. A fixture, never a game.

use super::super::{Counts, Game, Layout, ScenarioTape};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_core::control::combat as cb;
use gx_core::control::{self as ctl, Ctx, FrameKind};
use gx_core::legal::{self, class, code};
use gx_state::event::Event;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::Full;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};

group! {
    Combat;
    /// An attack declaration takes another creature of the seat than the
    /// one chosen (CR 508.1a).
    AttackerIgnored,
    /// An attack declaration takes the next opponent, not the one chosen (CR 508.1b).
    AttackTargetIgnored,
    /// Declaring attackers taps none of them (CR 508.1f).
    AttackersStayUntapped,
    /// A block declaration takes the next legal answer, not the one chosen (CR 509.1a).
    BlockChoiceIgnored,
    /// An attacker whose blockers all left the battlefield is unblocked again (CR 509.1h).
    BlockedFlagCleared,
    /// A permanent that leaves the battlefield keeps its combat role (CR 506.4).
    LeaverStaysInCombat,
    /// The combat check ignores a phased-out combatant until damage: it
    /// keeps its combat role after it phases out (CR 506.4, 702.26b).
    PhasedOutStaysInCombat,
    /// Combat damage to a seat changes no life total (CR 510.1a, 120.2a).
    UnblockedDealsNothing,
    /// A blocked attacker with no blocker left deals its damage to the seat
    /// it attacks (CR 510.1c).
    NoBlockerHitsPlayer,
    /// Blockers deal no combat damage to the attacker they block (CR 510.1d, 120.2a).
    BlockersDealNothing,
    /// Combat damage is dealt one creature at a time: a blocker dealt lethal
    /// damage is gone before it deals its own (CR 510.2).
    DamageOneAtATime,
    /// The end of combat removes nothing from combat (CR 511.3).
    CombatNeverEnds,
    /// A blocked attacker's damage is divided automatically, whatever its
    /// controller chooses: lethal to each blocker in block order, the rest
    /// to the last, a trampler's excess to what it attacks (CR 510.1c,
    /// 702.19b).
    DamageAutoDivided,
    /// Damage dealt to a creature destroys it at once, whatever its amount:
    /// the damage event's result is the destruction, not a mark (CR 120.5).
    DamageDestroysAtOnce,
    /// A wither or infect source's -1/-1 counters are marked as damage
    /// instead: the damage result is read as ordinary damage (CR 120.4c,
    /// 120.3d).
    WitherAsDamage,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::AttackerIgnored, &["508.1a"]),
    (M::AttackTargetIgnored, &["508.1b"]),
    (M::AttackersStayUntapped, &["508.1f"]),
    (M::BlockChoiceIgnored, &["509.1a"]),
    (M::BlockedFlagCleared, &["509.1h"]),
    (M::LeaverStaysInCombat, &["506.4"]),
    (M::PhasedOutStaysInCombat, &["506.4"]),
    (M::UnblockedDealsNothing, &["510.1a", "120.2a"]),
    (M::NoBlockerHitsPlayer, &["510.1c"]),
    (M::BlockersDealNothing, &["510.1d", "120.2a"]),
    (M::DamageOneAtATime, &["510.2"]),
    (M::CombatNeverEnds, &["511.3"]),
    (M::DamageAutoDivided, &["702.19b"]),
    (M::AttackTargetIgnored, &["802.3"]),
    (M::DamageDestroysAtOnce, &["120.5"]),
    (M::WitherAsDamage, &["120.4c"]),
];

/// A live combat row: (row, slot, flags).
type Row = (usize, usize, u8);
/// A used combat row: (row, slot, flags, live).
type AnyRow = (usize, usize, u8, bool);
/// A block pair: (blocker row, attacker row).
type Pair = (usize, usize);

const IN_COMBAT: u16 = status::ATTACKING | status::BLOCKING;
/// The combat damage step's index in `dsl::STEPS`.
const DAMAGE: u8 = 7;

impl<G: Layout> Game<G> {
    /// An `ATTACK(slot, target)` as the mutation reads it: another creature
    /// of the seat (CR 508.1a) or the next opponent (CR 508.1b).
    pub(in crate::run::engine) fn mutate_attack(
        &mut self,
        seat: u8,
        slot: u16,
        t: u32,
    ) -> (u16, u32) {
        match self.mutation {
            Mutation::AttackerIgnored => (self.other_attacker(seat, slot).unwrap_or(slot), t),
            Mutation::AttackTargetIgnored if t < cb::TARGET_OBJ => {
                let n = u32::from(self.seats);
                let next = (1..n)
                    .map(|k| (t + k) % n)
                    .find(|&s| s != u32::from(seat))
                    .unwrap_or(t);
                (slot, next)
            }
            _ if t < cb::TARGET_OBJ => self.ext_attack(seat, slot, self.cr_8_903_attack(seat, t)),
            _ => self.ext_attack(seat, slot, t),
        }
    }

    /// The legal index a combat damage amount is answered with: under
    /// `DamageAutoDivided`, the default amount (the automatic division)
    /// whatever the seat chose (CR 510.1c, 702.19b).
    pub(in crate::run::engine) fn mutate_assign(
        &mut self,
        dec: &ctl::Decision,
        index: u32,
    ) -> Result<u32, Refusal> {
        if self.mutation != Mutation::DamageAutoDivided {
            return Ok(index);
        }
        let auto = self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let Some(f) = cx.frame(dec.frame).filter(|f| f.kind == FrameKind::Choose) else {
                return Ok(None);
            };
            let Some(n) = cb::assign::default_amount(&mut cx, f) else {
                return Ok(None);
            };
            let want = code(class::CHOOSE, n);
            Ok((0..u32::from(dec.count))
                .find(|&i| legal::nth(&mut cx, f, dec.kind, i) == Some(want)))
        })?;
        Ok(auto.unwrap_or(index))
    }

    /// Another untapped creature `seat` controls that is not in combat.
    fn other_attacker(&mut self, seat: u8, slot: u16) -> Option<u16> {
        let n = self.n();
        let r = self.g.regions();
        let total = r.slots.len();
        (1..total)
            .map(|k| (usize::from(slot) + k) % total)
            .find(|&i| {
                !zone::bit(r.free, i)
                    && r.slots.get(i).is_some_and(|s| {
                        s.zone == zone::battlefield(n)
                            && s.controller() == seat
                            && s.status & (status::TAPPED | IN_COMBAT) == 0
                    })
            })
            .map(|i| i as u16)
    }

    /// Breaks the store after an action, for the combat mutations.
    pub(in crate::run::engine) fn combat_after(&mut self, b: &Before) {
        // The action entered the combat damage step (CR 510.1).
        let dealt = b.decided && b.cursor != DAMAGE && self.g.regions().turn_plan.cursor == DAMAGE;
        match self.mutation {
            Mutation::AttackersStayUntapped if b.decided => self.restore_bits(
                b,
                |o, s| {
                    o.status & status::TAPPED == 0
                        && s.status & (status::ATTACKING | status::TAPPED)
                            == status::ATTACKING | status::TAPPED
                },
                status::TAPPED,
                false,
            ),
            Mutation::CombatNeverEnds if b.decided => self.restore_bits(
                b,
                |o, s| o.status & IN_COMBAT != 0 && s.status & IN_COMBAT == 0,
                IN_COMBAT,
                true,
            ),
            // A leaver (by an op), a permanent whose controller changed in
            // place or one that phased out (any action) stays in combat
            // (506.4, 702.26b). The phasing mutant is the same wrong engine
            // seen from 702.26b: every 506.4 scenario must fail on both.
            Mutation::LeaverStaysInCombat | Mutation::PhasedOutStaysInCombat => {
                let op = !b.decided;
                self.restore_bits(
                    b,
                    |o, s| {
                        let stolen = s.zone == o.zone
                            && s.incarnation == o.incarnation
                            && s.controller() != o.controller();
                        let phased = s.status & status::PHASED_OUT != 0
                            && o.status & status::PHASED_OUT == 0;
                        o.status & IN_COMBAT != 0 && (op && s.zone != o.zone || stolen || phased)
                    },
                    IN_COMBAT,
                    true,
                );
            }
            Mutation::BlockedFlagCleared if !b.decided => self.unblock_left(b),
            Mutation::UnblockedDealsNothing if dealt => {
                for (s, l) in self.g.regions().seats.iter_mut().zip(&b.lives) {
                    s.life = *l;
                }
            }
            Mutation::BlockersDealNothing if dealt => self.undo_damage(b, combat_role::ATTACKER),
            Mutation::DamageOneAtATime if dealt => self.blockers_die_first(b),
            Mutation::NoBlockerHitsPlayer if dealt => self.lone_blocked_hits(),
            Mutation::DamageDestroysAtOnce => {
                let _ = self.damage_destroys();
            }
            Mutation::WitherAsDamage => {
                let _ = self.wither_as_damage();
            }
            _ => {}
        }
    }

    /// CR 120.5 broken: a creature with any marked damage is destroyed by the
    /// damage itself, not by the state-based check that lethal damage waits
    /// for.
    fn damage_destroys(&mut self) -> Result<(), Refusal> {
        use gx_state::zone::{self, Cause, Pos, pack_dest};
        use gx_view::derive::Buffer;
        const CREATURE: u16 = 1 << 3;
        let n = self.n();
        let bf = zone::battlefield(n);
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk).ok();
        let victims: Vec<(u32, u8)> = {
            let v = self.d.view();
            self.g
                .regions()
                .slots
                .iter()
                .enumerate()
                .filter(|(si, s)| {
                    s.zone == bf
                        && s.damage != 0
                        && gx_view::chars::get(&v, *si)
                            .is_some_and(|e| gx_view::chars::types(&e) & CREATURE != 0)
                })
                .map(|(si, s)| {
                    let o = ObjRef {
                        slot: si as u16,
                        incarnation: s.incarnation,
                    };
                    (o.to_u32(), s.owner())
                })
                .collect()
        };
        for (obj, owner) in victims {
            let dest = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
            self.emit(Event::zone_move(0, obj, dest, Cause::Destroy))?;
        }
        Ok(())
    }

    /// CR 120.4c, 120.3d broken: a -1/-1 counter from a wither or infect
    /// source is read as marked damage instead of a result of its own.
    fn wither_as_damage(&mut self) -> Result<(), Refusal> {
        use gx_view::sba_cand::counter;
        let bf = zone::battlefield(self.n());
        let list: Vec<(usize, u32, u32)> = {
            let slots: Vec<_> = self.g.regions().slots.iter().copied().enumerate().collect();
            let spill = self.g.facts().counter_spill;
            slots
                .into_iter()
                .filter(|(_, s)| s.zone == bf && s.damage == 0)
                .filter_map(|(si, s)| {
                    let k = gx_view::sba_cand::counters_in(spill, &s, counter::MINUS_ONE);
                    (k > 0).then(|| {
                        let o = ObjRef {
                            slot: si as u16,
                            incarnation: s.incarnation,
                        };
                        (si, k, o.to_u32())
                    })
                })
                .collect()
        };
        for (si, k, obj) in list {
            let c = u32::from(counter::MINUS_ONE) | k << 8;
            let ev = Event::new(
                gx_state::event::EventKind::RemoveCounters,
                0,
            )
            .with_a(obj)
            .with_c(c);
            self.emit(ev)?;
            self.write_slot(si, |x| x.damage = x.damage.saturating_add(k as u16));
        }
        Ok(())
    }

    /// Sets (`set`) or clears `bits` back to the old slot's on each slot `pick` selects.
    fn restore_bits(
        &mut self,
        b: &Before,
        pick: impl Fn(
            &store::d01_store_identity_zones::Slot,
            &store::d01_store_identity_zones::Slot,
        ) -> bool,
        bits: u16,
        set: bool,
    ) {
        for (s, o) in self.g.regions().slots.iter_mut().zip(&b.slots) {
            if pick(o, s) {
                if set {
                    s.status |= o.status & bits;
                } else {
                    s.status &= !bits;
                }
            }
        }
    }

    /// The live combat rows' (row, slot, flags), and the pairs (blocker row, attacker row).
    fn table(&mut self) -> (Vec<Row>, Vec<Pair>) {
        let (rows, pairs) = self.all_rows();
        let rows = rows
            .into_iter()
            .filter(|r| r.3)
            .map(|r| (r.0, r.1, r.2))
            .collect();
        (rows, pairs)
    }

    /// Every used row's (row, slot, flags, live), and the pairs.
    fn all_rows(&mut self) -> (Vec<AnyRow>, Vec<Pair>) {
        let g = &mut *self.g;
        let rows = (0..cb::n_rows(g))
            .filter_map(|i| {
                let c = cb::row(g, i)?;
                let o = ObjRef::from_u32(c.obj);
                let live = store::resolve(g.regions().slots, o).is_some();
                Some((i, usize::from(o.slot), c.flags, live))
            })
            .collect();
        let pairs = (0..cb::n_pairs(g))
            .filter_map(|i| {
                cb::pair(g, i).map(|p| (usize::from(p.blocker), usize::from(p.attacker)))
            })
            .collect();
        (rows, pairs)
    }

    /// CR 509.1h broken: an attacker whose blockers all left is unblocked again.
    fn unblock_left(&mut self, b: &Before) {
        let left = self
            .g
            .regions()
            .slots
            .iter()
            .zip(&b.slots)
            .any(|(s, o)| o.status & status::BLOCKING != 0 && s.zone != o.zone);
        if !left {
            return;
        }
        let (rows, pairs) = self.table();
        for &(i, _, f) in &rows {
            let blocked = pairs
                .iter()
                .any(|&(bl, at)| at == i && rows.iter().any(|r| r.0 == bl));
            if f & combat_role::MASK == combat_role::ATTACKER
                && !blocked
                && let Some(c) = self.g.regions().combatants.get_mut(i)
            {
                c.flags &= !combat_flag::BLOCKED;
            }
        }
    }

    /// Puts back the damage marked this action on every live row of `role`.
    fn undo_damage(&mut self, b: &Before, role: u8) {
        let (rows, _) = self.table();
        for (_, si, f) in rows {
            if f & combat_role::MASK == role {
                self.old_damage(b, si);
            }
        }
    }

    fn old_damage(&mut self, b: &Before, si: usize) {
        let old = b.slots.get(si).map_or(0, |o| o.damage);
        if let Some(s) = self.g.regions().slots.get_mut(si) {
            s.damage = old;
        }
    }

    /// CR 510.2 broken: attackers deal damage first, and a blocker dealt
    /// lethal damage is destroyed before it deals its own.
    fn blockers_die_first(&mut self, b: &Before) {
        let n = self.n();
        let bf = zone::battlefield(n);
        // A blocker before the action is gone: it died (its row is cleared, 506.4).
        let died = self
            .g
            .regions()
            .slots
            .iter()
            .zip(&b.slots)
            .any(|(s, o)| o.status & status::BLOCKING != 0 && o.zone == bf && s.zone != bf);
        if !died {
            return;
        }
        let (rows, _) = self.table();
        for (_, si, f) in rows {
            if f & combat_role::MASK == combat_role::ATTACKER && f & combat_flag::BLOCKED != 0 {
                self.old_damage(b, si);
            }
        }
    }

    /// CR 510.1c broken: a blocked attacker with no blocker left deals its
    /// power to the seat it attacks.
    fn lone_blocked_hits(&mut self) {
        let (rows, pairs) = self.table();
        let n = usize::from(self.seats);
        for &(i, si, f) in &rows {
            let lone = f & combat_role::MASK == combat_role::ATTACKER
                && f & combat_flag::BLOCKED != 0
                && !pairs
                    .iter()
                    .any(|&(bl, at)| at == i && rows.iter().any(|r| r.0 == bl));
            let target = cb::row(&mut *self.g, i).map_or(u32::MAX, |c| c.target);
            if !lone || target as usize >= n {
                continue;
            }
            let p = self.pt(si).map_or(0, |(p, _)| i32::from(p.max(0)));
            if let Some(s) = self.g.regions().seats.get_mut(target as usize) {
                s.life -= p;
            }
        }
    }
}
