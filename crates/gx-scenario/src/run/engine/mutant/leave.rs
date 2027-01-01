//! `gx-scenario::run::engine::mutant::leave`: a seat leaving the game
//! (CR 800.4a, 104.2a, 104.4a; 13 "Leave", gx-1a5f).
//!
//! `concede` runs `gx_core::control::game::leave`. The departure mutations
//! emulate a wrong engine around it: the leave rows without `GameOver`,
//! stolen objects put back after the exile, and a draw that names a winner.
//! A fixture, never a game.

use super::super::{Counts, Game, Layout, ScenarioTape};
use super::Mutation;
use crate::run::Refusal;
use core::mem::offset_of;
use gx_core::control::{self as ctl, Ctx, StepError};
use gx_state::event::emit::{dur, shield_dur};
use gx_state::event::{Event, EventKind, facet};
use gx_state::journal::Full;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Pos};

group! {
    Leave;
    /// A concession changes nothing (CR 104.3a).
    ConcedeIgnored,
    /// Objects a leaver controls but does not own stay on the battlefield (CR 800.4a).
    StolenStays,
    /// The last seat's departure writes no `GameOver` (CR 104.2a).
    NoGameOver,
    /// A game every seat left names the active seat its winner (CR 104.4a).
    DrawHasWinner,
    /// A departure is one batch: what a leaver controls is read before its
    /// control effects end, so with no own-zone card to hold the departure
    /// open a permanent its Aura took is exiled (CR 800.4a's "then").
    ThenIgnored,
    /// A seat that conceded leaves again through a stale `SeatLeaves` row
    /// (CR 800.4a: a seat that left no longer leaves again).
    StaleSeatLeaves,
    /// A concession rolls back every seat's open cast or activation, not
    /// only the leaver's, and leaves at once (CR 104.3a, 800.4a; #433).
    ConcedeRollsBackBystander,
    /// A departed seat's "until your next turn" effects end as it leaves (CR 800.4m).
    NextTurnEndsAtLeave,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ConcedeIgnored, &["104.3a"]),
    (M::StolenStays, &["800.4a"]),
    (M::NoGameOver, &["104.2a"]),
    (M::DrawHasWinner, &["104.4a"]),
    (M::ThenIgnored, &["800.4a"]),
    (M::StaleSeatLeaves, &["800.4a"]),
    (M::NextTurnEndsAtLeave, &["800.4m"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ConcedeRollsBackBystander,
    &["104.3a"],
    &["a-concession-waits-for-another-seats-open-cast"],
)];

impl<G: Layout> Game<G> {
    /// Seats `mask` leave the game (CR 104.3a, 800.4a), as the mutation allows.
    pub(in crate::run::engine) fn leave_seats(&mut self, mask: u8) -> Result<(), Refusal> {
        if self.cr_8_903_defers(mask)? {
            return Ok(());
        }
        match self.mutation {
            Mutation::StaleSeatLeaves => self.leave_keeping_stale_row(mask),
            Mutation::NoGameOver | Mutation::ThenIgnored => self.leave_rows_only(mask),
            Mutation::ConcedeRollsBackBystander => self.control(|g, d, log, env| {
                let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                ctl::game::abandon_casts(&mut cx, u8::MAX)?;
                ctl::game::leave(&mut cx, mask).map(|_| ())
            }),
            Mutation::NextTurnEndsAtLeave => {
                self.leave(mask)?;
                self.end_next_turn_records(mask)
            }
            Mutation::StolenStays => {
                let lent = self.lent(mask);
                self.leave(mask)?;
                self.put_back(&lent)
            }
            _ => self.leave(mask),
        }
    }

    /// CR 800.4a broken: a seat that left leaves again. The stale
    /// `SeatLeaves` row a rebuild keeps for a conceder (a waiting batch's own)
    /// lands after the concession's, and the log refuses the repeat.
    fn leave_keeping_stale_row(&mut self, mask: u8) -> Result<(), Refusal> {
        self.leave(mask)?;
        self.emit(Event::new(EventKind::SeatLeaves, 0).with_b(u32::from(mask)))
            .map(|_| ())
    }

    /// CR 800.4m broken: every live "until your next turn" record a seat of
    /// `mask` controls ends at the departure.
    fn end_next_turn_records(&mut self, mask: u8) -> Result<(), Refusal> {
        let ends: Vec<usize> = {
            let r = self.g.regions();
            r.ce.iter()
                .enumerate()
                .filter(|&(k, rec)| {
                    r.ce_free
                        .get(k / 32)
                        .is_some_and(|w| w & (1 << (k % 32)) == 0)
                        && matches!(
                            rec.dur_kind,
                            dur::UNTIL_YOUR_NEXT_TURN | dur::END_OF_YOUR_NEXT_TURN
                        )
                        && mask & (1 << rec.controller()) != 0
                })
                .map(|(k, _)| k)
                .collect()
        };
        // The rows of a made replacement last by the same words (07 "Shield lifetime").
        let rows: Vec<usize> = {
            let f = self.g.regions();
            let live = |k: usize| f.shields_free.get(k / 32).is_some_and(|w| w & (1 << (k % 32)) == 0);
            let next = shield_dur::UNTIL_YOUR_NEXT_TURN;
            let rows = f.shields.iter().enumerate();
            rows.filter(|&(k, sh)| live(k) && sh.expires() == next && mask & (1 << sh.controller()) != 0)
                .map(|(k, _)| k)
                .collect()
        };
        for k in ends {
            self.emit(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
        }
        for k in rows {
            self.emit(Event::new(EventKind::ShieldEnd, 0).with_c(k as u32))?;
        }
        Ok(())
    }

    /// Seats of `mask` still in the game whose departure waits for another
    /// seat's open cast or activation (`control::game::blocked`) are kept
    /// to be asked again after every action (CR 104.3a, #433).
    pub(in crate::run::engine) fn defer(&mut self, mask: u8) -> Result<(), Refusal> {
        let left = self.left_mask();
        let still = mask & !left;
        if still != 0 && self.blocked(still)? {
            self.deferred |= still;
        }
        Ok(())
    }

    /// The waiting concessions, asked again (after an action): the seats
    /// still in the game and no longer blocked leave now.
    pub(in crate::run::engine) fn leave_deferred(&mut self) -> Result<(), Refusal> {
        let mask = self.deferred & !self.left_mask();
        self.deferred = 0;
        if mask == 0 {
            return Ok(());
        }
        if self.blocked(mask)? {
            self.deferred = mask;
            return Ok(());
        }
        self.leave_seats(mask)?;
        self.defer(mask)
    }

    fn blocked(&mut self, mask: u8) -> Result<bool, Refusal> {
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            ctl::game::blocked(&mut cx, mask)
        })
    }

    fn left_mask(&mut self) -> u8 {
        let r = self.g.regions();
        r.header
            .seat_fields
            .get(offset_of!(SeatHeader, left))
            .copied()
            .unwrap_or(0)
    }

    /// The real departure: `control::game::leave`.
    fn leave(&mut self, mask: u8) -> Result<(), Refusal> {
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            ctl::game::leave(&mut cx, mask).map(|_| ())
        })
    }

    /// CR 104.2a broken: `stage_whole`'s rows as one batch, no `GameOver`.
    /// `ThenIgnored` takes it too: with no own-zone card that batch is the
    /// whole departure, read before the leaver's effects end (CR 800.4a).
    fn leave_rows_only(&mut self, mask: u8) -> Result<(), Refusal> {
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let mask = mask & cx.live_mask();
            if mask == 0 {
                return Ok(());
            }
            let env = &mut *cx.env;
            let n = ctl::game::stage_whole(cx.g, cx.d, &mut env.derive, mask, env.staged)?;
            let rows = env.staged.get(..n).ok_or(StepError::Derive)?;
            gx_core::act::act::<Full, Counts, G>(
                cx.g,
                cx.d,
                cx.log,
                &mut env.derive,
                rows,
                &[],
                &[],
            )
            .map(|_| ())
            .map_err(|_| StepError::Derive)
        })
    }

    /// Battlefield slots a leaver controls but does not own.
    fn lent(&mut self, mask: u8) -> Vec<usize> {
        let n = self.n();
        let r = self.g.regions();
        (0..r.slots.len())
            .filter(|&i| {
                !zone::bit(r.free, i)
                    && r.slots.get(i).is_some_and(|s| {
                        s.zone == zone::battlefield(n)
                            && mask & (1 << s.controller()) != 0
                            && mask & (1 << s.owner()) == 0
                    })
            })
            .collect()
    }

    /// CR 800.4a broken: each of `lent` that went to exile comes back.
    fn put_back(&mut self, lent: &[usize]) -> Result<(), Refusal> {
        let n = self.n();
        for &i in lent {
            if self
                .g
                .regions()
                .slots
                .get(i)
                .is_some_and(|s| s.zone == zone::exile(n))
            {
                self.move_slot_dirty(i, zone::exile(n), zone::battlefield(n), Pos::Top)?;
            }
        }
        Ok(())
    }

    /// CR 104.4a broken: a game over with no winner names the active seat.
    pub(in crate::run::engine) fn draw_mutation(&mut self) {
        if self.mutation != Mutation::DrawHasWinner {
            return;
        }
        let r = self.g.regions();
        let active = r.turn_plan.active;
        let over = r
            .header.seat_fields
            .get(offset_of!(SeatHeader, flags))
            .is_some_and(|f| f & ctl::GAME_OVER_FLAG != 0);
        let Some(w) = r.header.seat_fields.get_mut(offset_of!(SeatHeader, winners)) else {
            return;
        };
        if over && *w == 0 {
            *w = 1 << active;
            self.touched(None, None, facet::GAME);
        }
    }
}
