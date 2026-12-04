//! `gx-scenario::run::engine::mutant::cr_4_5`: the CR 400 to 514 lane
//! (zones, turn structure, the combat phase and the ending phase). Each
//! emulates one wrong turn engine around a decision verb: the turn left in
//! another step, or mana the step's end should have emptied given back. A
//! fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::event::{Event, EventKind, facet, mana};
use gx_state::zone::{self, Pos, status};

group! {
    Cr45;
    /// The draw step gives no priority: the turn goes on to the first main
    /// phase (CR 504.2).
    DrawGivesNoPriority,
    /// The first main phase gives no priority (CR 505.6).
    Main1GivesNoPriority,
    /// The second main phase is skipped: the turn goes on to the end step
    /// (CR 505.1, 500.1).
    Main2Skipped,
    /// The beginning of combat step gives no priority, and is no step of the
    /// combat phase (CR 507.2, 506.1).
    BeginCombatGivesNoPriority,
    /// The declare attackers step gives no priority: the turn goes on to
    /// declare blockers (CR 508.2).
    AttackersGiveNoPriority,
    /// The declare blockers step gives no priority: the turn goes on to
    /// combat damage (CR 509.2).
    BlockersGiveNoPriority,
    /// The end of combat step gives no priority: the turn goes on to the
    /// second main phase (CR 511.1).
    EndCombatGivesNoPriority,
    /// The end step gives no priority, and is no step of the ending phase:
    /// the turn goes on to cleanup (CR 513.1, 512.1).
    EndStepGivesNoPriority,
    /// The upkeep step is missing: the beginning phase goes from untap to
    /// draw (CR 501.1).
    UpkeepStepMissing,
    /// Declaring attackers makes none of them an attacking creature (CR 508.1k).
    AttackersNotInCombat,
    /// Declaring blockers makes none of them a blocking creature (CR 509.1g).
    BlockersNotInCombat,
    /// An unblocked attacker's damage goes to the next seat, not the one it
    /// attacks (CR 510.1b).
    UnblockedHitsNextSeat,
    /// Tapping a creature removes it from combat (CR 506.4b).
    TapRemovesFromCombat,
    /// The stack resolves bottom first (CR 405.2, 405.5, 117.7).
    StackResolvesBottomFirst,
    /// The card table gives every permanent the creature type, so a
    /// noncreature permanent attacks (CR 506.3).
    NoncreaturesAttack,
    /// "At the beginning of your upkeep" triggers as the draw step begins
    /// (CR 500.6, 503.1a).
    UpkeepTriggerLate,
    /// A step ends when one seat passes, not when all pass in succession
    /// (CR 505.2).
    FirstPassEndsStep,
    /// Unspent mana stays in a pool when a step ends (CR 500.5).
    PoolSurvivesStep,
    /// A special action uses the stack: playing a land puts it there instead of
    /// onto the battlefield, so it can be responded to (CR 116.1, 405.6d).
    SpecialActionUsesStack,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::DrawGivesNoPriority, &["504.2"]),
    (M::Main1GivesNoPriority, &["505.6"]),
    (M::Main2Skipped, &["505.1", "500.1"]),
    (M::BeginCombatGivesNoPriority, &["507.2", "506.1"]),
    (M::AttackersGiveNoPriority, &["508.2"]),
    (M::BlockersGiveNoPriority, &["509.2"]),
    (M::EndCombatGivesNoPriority, &["511.1"]),
    (M::EndStepGivesNoPriority, &["513.1", "512.1"]),
    (M::UpkeepStepMissing, &["501.1"]),
    (M::AttackersNotInCombat, &["508.1k", "508.1"]),
    (M::BlockersNotInCombat, &["509.1g", "509.1"]),
    (M::UnblockedHitsNextSeat, &["510.1b", "510.1"]),
    (M::TapRemovesFromCombat, &["506.4b"]),
    (M::NoncreaturesAttack, &["506.3"]),
    (M::UpkeepTriggerLate, &["500.6", "503.1a"]),
    (M::StackResolvesBottomFirst, &["405.2", "405.5", "117.7"]),
    (M::FirstPassEndsStep, &["505.2"]),
    (M::PoolSurvivesStep, &["500.5"]),
    (M::SpecialActionUsesStack, &["116.1", "405.6d"]),
];

/// `dsl::STEPS` indexes.
const UPKEEP: u8 = 1;
const DRAW: u8 = 2;
const MAIN1: u8 = 3;
const BEGIN_COMBAT: u8 = 4;
const ATTACKERS: u8 = 5;
const BLOCKERS: u8 = 6;
const DAMAGE: u8 = 7;
const END_COMBAT: u8 = 8;
const MAIN2: u8 = 9;
const END: u8 = 10;
const CLEANUP: u8 = 11;

/// What the mutation saw before an action: every seat's pool.
#[derive(Default)]
pub(super) struct Saved {
    pools: Vec<[u32; mana::CELLS]>,
    /// The stack was turned over before the action.
    flipped: bool,
    /// Each seat's lands played this turn before the action
    /// ([`Mutation::SpecialActionUsesStack`]).
    lands: Vec<u8>,
}

/// Both combat roles' status bits.
const IN_COMBAT: u16 = status::ATTACKING | status::BLOCKING;

impl<G: Layout> Game<G> {
    /// Notes the pools, when the mutation gives mana back.
    pub(super) fn cr45_before(&mut self, decided: bool) -> Saved {
        match self.mutation {
            Mutation::PoolSurvivesStep => Saved {
                pools: (0..self.seats as usize).map(|s| self.pool_cells(s)).collect(),
                flipped: false,
                lands: Vec::new(),
            },
            Mutation::SpecialActionUsesStack => Saved {
                pools: Vec::new(),
                flipped: false,
                lands: self.g.regions().seats.iter().map(|s| s.lands_played).collect(),
            },
            Mutation::StackResolvesBottomFirst if decided => Saved {
                pools: Vec::new(),
                flipped: self.flip_stack(),
                lands: Vec::new(),
            },
            _ => Saved::default(),
        }
    }

    /// Turns the stack over when it holds two or more objects.
    fn flip_stack(&mut self) -> bool {
        let z = zone::stack(self.n());
        let r = self.g.regions();
        let Some(h) = zone::header_of(r.index, z) else {
            return false;
        };
        let (s, len) = (r.zones[h].start as usize, r.zones[h].len as usize);
        if len < 2 {
            return false;
        }
        r.order[s..s + len].reverse();
        true
    }

    /// Breaks the turn after a decision verb: it stopped in a step the
    /// mutation moves, or a step that should still wait went on.
    pub(super) fn cr45_after(&mut self, b: &Before) {
        if b.cr45.flipped {
            self.flip_stack();
        }
        match self.mutation {
            Mutation::TapRemovesFromCombat if !b.decided => self.tap_leaves_combat(b),
            Mutation::UnblockedHitsNextSeat if b.decided => self.damage_to_next(b),
            Mutation::SpecialActionUsesStack => {
                let _ = self.land_to_stack(b);
            }
            _ => {}
        }
        if b.decided {
            self.cr45_step(b);
        }
    }

    /// The step-skipping mutations, after a decided action.
    fn cr45_step(&mut self, b: &Before) {
        let now = self.g.regions().turn_plan.cursor;
        let mutation = self.mutation;
        let to = match mutation {
            Mutation::DrawGivesNoPriority if now == DRAW => MAIN1,
            Mutation::UpkeepStepMissing if now == UPKEEP => DRAW,
            Mutation::AttackersNotInCombat if now == ATTACKERS => {
                self.clear_bits(status::ATTACKING);
                return;
            }
            Mutation::BlockersNotInCombat if now == BLOCKERS => {
                self.clear_bits(status::BLOCKING);
                return;
            }
            Mutation::Main1GivesNoPriority if now == MAIN1 => BEGIN_COMBAT,
            Mutation::Main2Skipped if now == MAIN2 => END,
            Mutation::BeginCombatGivesNoPriority if now == BEGIN_COMBAT => ATTACKERS,
            Mutation::AttackersGiveNoPriority if now == ATTACKERS && b.cursor == ATTACKERS => {
                BLOCKERS
            }
            Mutation::BlockersGiveNoPriority if now == BLOCKERS => DAMAGE,
            Mutation::EndCombatGivesNoPriority if now == END_COMBAT => MAIN2,
            Mutation::EndStepGivesNoPriority if now == END => CLEANUP,
            Mutation::FirstPassEndsStep if now == b.cursor && self.passed_once() => now + 1,
            Mutation::PoolSurvivesStep if now != b.cursor => {
                self.give_back(&b.cr45);
                return;
            }
            _ => return,
        };
        self.g.regions().turn_plan.cursor = to;
        self.touched(None, None, facet::TURN_PLAN);
    }

    /// CR 116.1, 405.6d broken: the land a seat played in this action goes onto
    /// the stack, so the play can be responded to.
    fn land_to_stack(&mut self, b: &Before) -> Result<(), Refusal> {
        let played: Vec<usize> = self
            .g
            .regions()
            .seats
            .iter()
            .enumerate()
            .filter(|&(i, s)| b.cr45.lands.get(i).is_some_and(|&old| s.lands_played > old))
            .map(|(i, _)| i)
            .collect();
        if played.is_empty() {
            return Ok(());
        }
        let n = self.n();
        let bf = zone::battlefield(n);
        let stack = zone::stack(n);
        let entered: Option<usize> = (0..b.slots.len()).find(|&i| {
            let s = self.g.regions().slots[i];
            s.zone == bf
                && b.slots[i].zone != bf
                && played.contains(&usize::from(s.controller()))
        });
        match entered {
            Some(si) => self.move_slot_dirty(si, bf, stack, Pos::Top),
            None => Ok(()),
        }
    }

    /// Clears `bits` on every slot.
    fn clear_bits(&mut self, bits: u16) {
        for s in self.g.regions().slots.iter_mut() {
            s.status &= !bits;
        }
    }

    /// A creature tapped by the action leaves combat.
    fn tap_leaves_combat(&mut self, b: &Before) {
        for (s, o) in self.g.regions().slots.iter_mut().zip(&b.slots) {
            if o.status & status::TAPPED == 0 && s.status & status::TAPPED != 0 {
                s.status &= !IN_COMBAT;
            }
        }
    }

    /// Life lost this action by a seat goes to the next seat but the active one.
    fn damage_to_next(&mut self, b: &Before) {
        if b.cursor == DAMAGE || self.g.regions().turn_plan.cursor != DAMAGE {
            return;
        }
        let seats = self.seats as usize;
        let active = self.g.regions().turn_plan.active as usize;
        for t in 0..seats {
            let (Some(old), Some(now)) = (
                b.lives.get(t).copied(),
                self.g.regions().seats.get(t).map(|s| s.life),
            ) else {
                continue;
            };
            let Some(other) = (1..seats).map(|k| (t + k) % seats).find(|&s| s != active) else {
                continue;
            };
            if now < old && let Some(s) = self.g.regions().seats.get_mut(other) {
                s.life -= old - now;
                if let Some(s) = self.g.regions().seats.get_mut(t) {
                    s.life = old;
                }
                return;
            }
        }
    }

    /// A seat other than the active one holds priority in a step, so one
    /// seat has passed and not all.
    fn passed_once(&mut self) -> bool {
        let active = self.g.regions().turn_plan.active;
        let Ok(Some(d)) = self.pending() else {
            return false;
        };
        d.kind == gx_core::control::DecisionKind::Priority && d.answerer != active
    }

    /// Adds back what a step's end emptied from each pool.
    fn give_back(&mut self, saved: &Saved) {
        for (seat, before) in saved.pools.iter().enumerate() {
            let now = self.pool_cells(seat);
            for &c in before.iter().filter(|c| mana::count(**c) > 0) {
                let key = mana::key_of(c);
                let left: u16 = now
                    .iter()
                    .filter(|x| mana::key_of(**x) == key)
                    .map(|x| mana::count(*x))
                    .sum();
                let lost = mana::count(c).saturating_sub(left);
                if lost > 0 {
                    let ev = Event::new(EventKind::AddMana, 0)
                        .with_seat(seat as u8)
                        .with_c(mana::word(key, lost.min(255) as u8));
                    let _ = self.emit(ev);
                }
            }
        }
    }
}

impl Mutation {
    /// The step (`dsl::STEPS` index) an "at the beginning of your upkeep"
    /// row listens to.
    pub(in crate::run::engine) fn upkeep_trigger(self) -> u8 {
        if self == Mutation::UpkeepTriggerLate {
            DRAW
        } else {
            UPKEEP
        }
    }
}
