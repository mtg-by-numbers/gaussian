//! `gx-scenario::run::engine::mutant::leave`: a seat leaving the game
//! (CR 800.4a, 104.2a, 104.4a, 800.4e, 800.4j; 13 "Leave", gx-1a5f).
//!
//! `concede` runs `gx_core::control::game::leave`. The departure mutations
//! emulate a wrong engine around it: a bare `SeatLeaves` (the departure
//! moves nothing), the leave rows without `GameOver`, stolen objects put
//! back after the exile, the active seat's turn passed to its end, combat
//! damage dealt to a departed seat, and a draw that names a winner. A
//! fixture, never a game.

use super::super::verbs::{Answer, Kind};
use super::super::{Counts, Game, Layout, ScenarioTape};
use super::{Before, Mutation};
use crate::dsl::{Action, Seat, Verb};
use crate::run::Refusal;
use core::mem::offset_of;
use gx_core::control::combat::{self as cb, TARGET_OBJ};
use gx_core::control::{self as ctl, Ctx, DecisionKind, StepError};
use gx_core::legal::{class, code};
use gx_state::event::{Event, EventKind, facet};
use gx_state::journal::Full;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Pos};

group! {
    Leave;
    /// A concession changes nothing (CR 104.3a).
    ConcedeIgnored,
    /// A concession in a multiplayer game ends it: every other seat but the
    /// active one leaves too (CR 800.4).
    LeaveEndsGame,
    /// A leaving seat's departure is one bare `SeatLeaves`: its objects stay (CR 800.4a).
    LeaverKeepsObjects,
    /// Objects a leaver controls but does not own stay on the battlefield (CR 800.4a).
    StolenStays,
    /// The last seat's departure writes no `GameOver` (CR 104.2a).
    NoGameOver,
    /// A game every seat left names the active seat its winner (CR 104.4a).
    DrawHasWinner,
    /// Combat damage is dealt to a seat that left the game (CR 800.4e).
    DamageToLeaver,
    /// The active seat's departure ends the turn: priority passes on to the
    /// next turn (CR 800.4j).
    ActiveLeaveEndsTurn,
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
    (M::LeaveEndsGame, &["800.4"]),
    (M::LeaverKeepsObjects, &["800.4a"]),
    (M::StolenStays, &["800.4a"]),
    (M::NoGameOver, &["104.2a"]),
    (M::DrawHasWinner, &["104.4a"]),
    (M::DamageToLeaver, &["800.4e"]),
    (M::ActiveLeaveEndsTurn, &["800.4j"]),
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

/// The combat damage step's index in `dsl::STEPS`.
const DAMAGE: u8 = 7;
/// Passes the 800.4j mutation answers before giving up.
const PASSES: usize = 64;

impl<G: Layout> Game<G> {
    /// Seats `mask` leave the game (CR 104.3a, 800.4a), as the mutation allows.
    pub(in crate::run::engine) fn leave_seats(&mut self, mask: u8) -> Result<(), Refusal> {
        if self.cr_8_903_defers(mask)? {
            return Ok(());
        }
        match self.mutation {
            Mutation::StaleSeatLeaves => self.leave_keeping_stale_row(mask),
            Mutation::LeaverKeepsObjects => {
                let ev = Event::new(EventKind::SeatLeaves, 0).with_b(u32::from(mask));
                self.emit(ev).map(|_| ())
            }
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
            Mutation::ActiveLeaveEndsTurn => {
                let active = self.g.regions().turn_plan.active;
                self.leave(mask)?;
                if mask & (1 << active) != 0 {
                    self.pass_to_next_turn()?;
                }
                Ok(())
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
                        && rec.dur_kind == gx_state::event::emit::dur::UNTIL_YOUR_NEXT_TURN
                        && mask & (1 << rec.controller()) != 0
                })
                .map(|(k, _)| k)
                .collect()
        };
        for k in ends {
            self.emit(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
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

    /// CR 800.4j broken: every seat passes until the next turn begins.
    fn pass_to_next_turn(&mut self) -> Result<(), Refusal> {
        let turns = self.log.of(EventKind::TurnBegin as u8);
        for _ in 0..PASSES {
            if self.log.of(EventKind::TurnBegin as u8) > turns {
                break;
            }
            let Some(dec) = self.pending()? else { break };
            if dec.kind != DecisionKind::Priority {
                break;
            }
            let pass = Action {
                seat: Seat(dec.answerer),
                verb: Verb::Pass,
                args: Vec::new(),
            };
            let ans = Answer {
                want: code(class::PASS, 0),
                alt: None,
                kind: Kind::Verb,
            };
            self.answer(&pass, ans)?;
        }
        Ok(())
    }

    /// The departure mutations' store edits after an action.
    pub(in crate::run::engine) fn leave_after(&mut self, b: &Before) {
        let dealt = b.decided && b.cursor != DAMAGE && self.g.regions().turn_plan.cursor == DAMAGE;
        if self.mutation == Mutation::DamageToLeaver && dealt {
            self.hit_leavers();
        }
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

    /// CR 800.4e broken: each attacker at a departed seat deals it its power.
    fn hit_leavers(&mut self) {
        let left = self
            .g
            .regions()
            .header.seat_fields
            .get(offset_of!(SeatHeader, left))
            .copied()
            .unwrap_or(0);
        let mut hits = Vec::new();
        for i in 0..cb::n_rows(&mut *self.g) {
            let Some(c) = cb::row(&mut *self.g, i) else {
                continue;
            };
            let o = ObjRef::from_u32(c.obj);
            let live = store::resolve(self.g.regions().slots, o).is_some();
            let attacker = c.flags & gx_state::event::emit::combat_role::MASK
                == gx_state::event::emit::combat_role::ATTACKER;
            if live && attacker && c.target < TARGET_OBJ && left & (1 << c.target) != 0 {
                hits.push((usize::from(o.slot), c.target as usize));
            }
        }
        for (si, seat) in hits {
            let p = self.pt(si).map_or(0, |(p, _)| i32::from(p.max(0)));
            if let Some(s) = self.g.regions().seats.get_mut(seat) {
                s.life -= p;
            }
        }
    }
}
