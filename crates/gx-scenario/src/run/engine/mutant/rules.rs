//! `gx-scenario::run::engine::mutant::rules`: the rule-family mutations
//! (603 triggers, 704 state-based actions, 601 casting, the priority checks
//! of 500 to 514). Each emulates a wrong engine around one decision verb:
//! a fact hidden from the verb and restored after it, a stub read as
//! another, or the turn left in another step. A fixture, never a game.

use super::super::{Game, Layout};
use super::Mutation;
use gx_state::event::{Event, EventKind, mana};
use gx_state::zone::{self, status};
use gx_view::trig_index::stub as trig;

/// The upkeep, untap, draw and cleanup indexes of `dsl::STEPS`.
const UNTAP: u8 = 0;
const UPKEEP: u8 = 1;
const DRAW: u8 = 2;
const CLEANUP: u8 = 11;

/// Facts one decision verb did not see.
#[derive(Default)]
pub(in crate::run::engine) struct Hidden {
    /// (slot, damage, status bits) hidden.
    slots: Vec<(usize, u16, u16)>,
    /// (seat, life) hidden.
    lives: Vec<(usize, i32)>,
    /// Departed seats' bits of the left mask (13-seat-header byte 4) hidden.
    left: u8,
}

impl<G: Layout> Game<G> {
    /// A trigger stub id as the mutation reads it; `None`: no stub at all.
    pub(in crate::run::engine) fn trig_stub(&self, id: u16) -> Option<u16> {
        match self.mutation {
            Mutation::LeaveTriggersIgnored
                if matches!(
                    id,
                    trig::DEATH_WATCH | trig::OWN_DEATH_WATCH | trig::BATCH_DEATH_WATCH
                ) =>
            {
                None
            }
            Mutation::TriggerEventMisread
                if matches!(
                    id,
                    trig::DEATH_WATCH | trig::OWN_DEATH_WATCH | trig::BATCH_DEATH_WATCH
                ) =>
            {
                Some(trig::ENTER_WATCH)
            }
            Mutation::BatchTriggerPerObject if id == trig::BATCH_DEATH_WATCH => {
                Some(trig::DEATH_WATCH)
            }
            _ => Some(id),
        }
    }

    /// Hides from a decision verb what the mutation ignores.
    pub(in crate::run::engine) fn hide(&mut self) -> Hidden {
        let mut h = Hidden::default();
        let (dmg, bits) = match self.mutation {
            Mutation::LeftSeatTakesTurn => {
                h.left = self.set_left(0);
                return h;
            }
            Mutation::SbaSkipped | Mutation::SbaOneAtATime => {
                self.hide_lives(&mut h);
                return h;
            }
            Mutation::SbaActiveSeatOnly => {
                // The verb's seat is the priority holder: a pass by the
                // active seat gives priority to another seat, unchecked.
                let r = self.g.regions();
                if r.seat_fields[3] == r.turn_plan.active {
                    self.hide_lives(&mut h);
                }
                return h;
            }
            Mutation::LethalIgnored => (true, 0),
            Mutation::DeathtouchIgnored => (false, status::DEATHTOUCHED),
            Mutation::TokensStay => (false, status::TOKEN),
            _ => return h,
        };
        let n = self.n();
        let live: Vec<usize> = {
            let r = self.g.regions();
            (0..r.slots.len())
                .filter(|&i| !zone::bit(r.free, i))
                .filter(|&i| {
                    !dmg || r
                        .slots
                        .get(i)
                        .is_some_and(|s| s.zone == zone::battlefield(n))
                })
                .collect()
        };
        for si in live {
            let Some(s) = self.g.regions().slots.get(si).copied() else {
                continue;
            };
            let d = if dmg { s.damage } else { 0 };
            let b = s.status & bits;
            if d != 0 || b != 0 {
                h.slots.push((si, d, b));
                self.write_slot(si, |x| {
                    x.damage -= d;
                    x.status &= !b;
                });
            }
        }
        h
    }

    fn hide_lives(&mut self, h: &mut Hidden) {
        let seats = self.seats as usize;
        let mut first = true;
        for s in 0..seats {
            let Some(l) = self.g.regions().seats.get(s).map(|x| x.life) else {
                continue;
            };
            if l > 0 {
                continue;
            }
            if first && self.mutation == Mutation::SbaOneAtATime {
                first = false;
                continue;
            }
            h.lives.push((s, l));
            self.set_life(s, 1);
        }
    }

    /// Writes the departed-seat mask, marking the turn facets; returns the old one.
    fn set_left(&mut self, mask: u8) -> u8 {
        let old = self.g.regions().seat_fields[4];
        if old != mask {
            self.g.regions().seat_fields[4] = mask;
            self.touched(
                None,
                None,
                gx_state::event::facet::TURN | gx_state::event::facet::CONTROL,
            );
        }
        old
    }

    /// Restores what [`Game::hide`] hid, where the object is still there.
    pub(in crate::run::engine) fn unhide(&mut self, h: &Hidden) {
        if h.left != 0 {
            let now = self.g.regions().seat_fields[4];
            self.set_left(now | h.left);
        }
        for &(si, d, b) in &h.slots {
            self.write_slot(si, |x| {
                x.damage = x.damage.saturating_add(d);
                x.status |= b;
            });
        }
        for &(s, l) in &h.lives {
            if self.g.regions().seats.get(s).is_some_and(|x| x.life == 1) {
                self.set_life(s, l);
            }
        }
    }

    /// After a verb that began a turn and stopped in its upkeep: the turn
    /// left in the step the mutation gives priority in (502.4, 514.3, 503.1).
    pub(in crate::run::engine) fn turn_mutation(&mut self, turns: u32) {
        let to = match self.mutation {
            Mutation::PriorityInUntap => UNTAP,
            Mutation::PriorityInCleanup => CLEANUP,
            Mutation::UpkeepWithoutPriority => DRAW,
            _ => return,
        };
        let began = self.log.of(EventKind::TurnBegin as u8) > turns;
        if !began || self.g.regions().turn_plan.cursor != UPKEEP {
            return;
        }
        self.g.regions().turn_plan.cursor = to;
        self.touched(None, None, gx_state::event::facet::TURN_PLAN);
    }

    /// The pool's cells, for [`Mutation::FreeCast`].
    pub(in crate::run::engine) fn pool_cells(&mut self, seat: usize) -> [u32; mana::CELLS] {
        let mut out = [0u32; mana::CELLS];
        if let Some(s) = self.g.regions().seats.get(seat) {
            for (i, c) in out.iter_mut().enumerate() {
                *c = mana::cell(&s.mana_pool, i);
            }
        }
        out
    }

    /// Gives back every unit a cast spent: the pool as before (601.2h broken).
    pub(in crate::run::engine) fn refund(&mut self, seat: u8, before: &[u32; mana::CELLS]) {
        if self.mutation != Mutation::FreeCast {
            return;
        }
        let now = self.pool_cells(seat as usize);
        for &c in before.iter().filter(|c| mana::count(**c) > 0) {
            let key = mana::key_of(c);
            let left: u16 = now
                .iter()
                .filter(|x| mana::key_of(**x) == key)
                .map(|x| mana::count(*x))
                .sum();
            let spent = mana::count(c).saturating_sub(left);
            if spent > 0 {
                let ev = Event::new(EventKind::AddMana, 0)
                    .with_seat(seat)
                    .with_c(mana::word(key, spent.min(255) as u8));
                let _ = self.emit(ev);
            }
        }
    }
}

impl<G: Layout> Game<G> {
    /// [`Mutation::CleanupNoRecheck`]: priority given in a cleanup step is
    /// passed by every seat at once, as an engine that read no action
    /// performed would give none, so the turn goes on past the cleanup.
    pub(in crate::run::engine) fn cleanup_mutation(&mut self) -> Result<(), crate::run::Refusal> {
        if self.mutation != Mutation::CleanupNoRecheck {
            return Ok(());
        }
        for _ in 0..16 {
            if self.g.regions().turn_plan.cursor != CLEANUP {
                return Ok(());
            }
            let Some(d) = self.pending()? else {
                return Ok(());
            };
            if d.kind != gx_core::control::DecisionKind::Priority {
                return Ok(());
            }
            let pass = crate::dsl::Action {
                seat: crate::dsl::Seat(d.answerer),
                verb: crate::dsl::Verb::Pass,
                args: Vec::new(),
            };
            let ans = super::super::verbs::Answer {
                want: gx_core::legal::code(gx_core::legal::class::PASS, 0),
                alt: None,
                kind: super::super::verbs::Kind::Verb,
            };
            self.answer(&pass, ans)?;
        }
        Ok(())
    }
}

impl<G: crate::run::engine::Layout> crate::run::engine::Game<G> {
    /// A `[setup]` tape result as the mutation reads it.
    pub(in crate::run::engine) fn mutate_tape(
        &self,
        t: &crate::dsl::TapeEntry,
    ) -> crate::dsl::TapeEntry {
        use crate::dsl::{Seat, TapeEntry};
        match (self.mutation, t) {
            (super::Mutation::SeatingIgnored, TapeEntry::Seating(s)) if self.seats > 0 => {
                TapeEntry::Seating(Seat((s.0 + 1) % self.seats))
            }
            _ => t.clone(),
        }
    }
}

// Moved from `mutant.rs` (w7-token: its line ratchet).
impl<G: Layout> Game<G> {
    /// Breaks the deal after `control::game` dealt (CR 103.5).
    pub(in crate::run::engine) fn mutate_deal(&mut self) -> Result<(), crate::run::Refusal> {
        if self.mutation != Mutation::DealShort {
            return Ok(());
        }
        for s in 0..self.seats as usize {
            let mut r = self.g.regions();
            let Some(&slot) = zone::segment(r.order, r.zones, r.index, zone::hand(s)).first()
            else {
                continue;
            };
            r.parts()
                .move_slot(slot, zone::hand(s), zone::library(s), zone::Pos::Top)
                .map_err(|e| super::super::refused(format!("{e:?}")))?;
        }
        Ok(())
    }
}
