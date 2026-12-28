//! `gx-core::exec` WIN_GAME, DRAW_GAME, RESTART (CR 104, 104.4, 727): the game lane's family. A stub: every op routed
//! here ends the routine with [`ExecError::Unsupported`], as the dispatcher
//! did before the family existed. The game lane replaces the body of
//! [`Exec::game_end_step`] (and adds its own helpers in this file); the router
//! (`route.rs`) is seams-owned and never edited.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none; it runs only for these ops, and today that stops the routine.

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use gx_prog::op::{Arg, Opcode};
use gx_state::event::{Event, EventKind as K, verify};

use gx_view::repl_index;

use super::super::{Exec, ExecError, FLAGS_AT, LEFT_AT, derive_err, each, live};
use super::At;
use crate::replace;

impl Exec<'_> {
    /// Runs one of WIN_GAME, DRAW_GAME, RESTART (CR 104, 104.4, 727).
    pub(super) fn game_end_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = (d, log, chance, core::marker::PhantomData::<J>);
        let &At { routine, ins, pc } = at;
        let op = ins.op;
        let flags = g
            .regions()
            .header
            .seat_fields
            .get(super::super::FLAGS_AT)
            .copied()
            .unwrap_or(0);
        // A game already over ends no more (CR 104.2a); a restart needs the
        // restart family (CR 728), still unbuilt.
        match op {
            Opcode::Restart => Err(ExecError::Unsupported(op)),
            _ if flags & verify::GAME_OVER != 0 => Ok(()),
            Opcode::DrawGame => {
                // CR 104.4c: the game is a draw, no seat wins.
                // Wrong engine (CR 104.4c): the first seat wins the "draw".
                let winner = u32::from(gx_state::mutant::on("draw-effect-seat-one-wins"));
                // Engine point (CR 104.4): wrong, a draw is a win for every seat left.
                let winner = if gx_state::mutant::on("draw-everyone-wins") {
                    every_seat_left(g)
                } else {
                    winner
                };
                self.stage(Event::new(K::GameOver, 0).with_b(winner), pc)
            }
            _ => {
                let Some(w) = self.val(routine, ins.args[0], pc, op)? else {
                    return Ok(());
                };
                let s = Self::seat(g, w, pc, op)?;
                let left = g
                    .regions()
                    .header
                    .seat_fields
                    .get(super::super::LEFT_AT)
                    .copied()
                    .unwrap_or(0);
                // CR 104.3f: a seat that has lost wins nothing. Engine point
                // (CR 104.3f): wrong, a seat that lost wins anyway.
                if left & (1 << s) != 0 && !gx_state::mutant::on("lost-seat-wins") {
                    return Ok(());
                }
                // CR 104.2b: the effect's player wins; in a game of more
                // than two every other seat loses with the game's end.
                self.stage(Event::new(K::GameOver, 0).with_b(win_mask(g, s)), pc)
            }
        }
    }

    /// `SET_LIFE` (CR 119.5): one loss or one gain of the difference, never a
    /// "set" event. A seat that left the game neither gains nor loses life
    /// (CR 800.4i): its last known total stays.
    pub(in crate::exec) fn set_life<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        s: u8,
        total: u32,
        source: u32,
        pc: u16,
    ) -> Result<(), ExecError> {
        if departed(g, s) {
            return Ok(());
        }
        // A life total is signed (CR 107.1b allows a negative total); the
        // difference is taken wide, so it never wraps.
        let total = i64::from(total as i32);
        let (op, seat) = (Opcode::SetLife, g.regions().seats.get(usize::from(s)));
        let life = i64::from(seat.ok_or(ExecError::Operand { pc, op })?.life);
        let diff = total - life;
        let n = u32::try_from(diff.unsigned_abs()).unwrap_or(u32::MAX);
        // Engine point (CR 119.5): wrong, a higher total is reached by a loss.
        if diff > 0 && gx_state::mutant::on("set-life-up-is-a-loss") {
            self.stage(Event::lose_life(0, s, n, source), pc)?;
        } else if diff > 0 {
            self.stage(Event::gain_life(0, s, n, source), pc)?;
        } else if diff < 0 {
            self.stage(Event::lose_life(0, s, n, source), pc)?;
        }
        Ok(())
    }

    /// `EXCHANGE_LIFE` (CR 701.12a, 119.5): the lower total gains and the
    /// higher loses the difference, at once. CR 119.7 and 119.8: when a
    /// "can't gain life" or "can't lose life" effect stops either half, the
    /// exchange does not happen at all, neither total changes. CR 800.4i: a
    /// seat that left the game has no life to exchange, so nothing happens.
    pub(in crate::exec) fn exchange_life<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        [x, y]: [u8; 2],
        source: u32,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if departed(g, x) || departed(g, y) || exchange_ignored() {
            return Ok(());
        }
        let (lx, ly) = {
            let r = g.regions();
            let at = |s: u8| r.seats.get(usize::from(s)).map_or(0, |t| t.life);
            (at(x), at(y))
        };
        if lx == ly {
            return Ok(());
        }
        let (lo, hi) = if lx < ly { (x, y) } else { (y, x) };
        let n = ly.abs_diff(lx);
        let (gain, lose) = (
            Event::gain_life(0, lo, n, source),
            Event::lose_life(0, hi, n, source),
        );
        if self.life_barred(g, d, &[gain, lose], pc)? {
            return Ok(());
        }
        self.stage(gain, pc)?;
        // Engine point `exchange-life-higher-keeps` (CR 701.12c).
        if gx_state::mutant::on("exchange-life-higher-keeps") {
            return Ok(());
        }
        self.stage(lose, pc)
    }

    /// Whether a "can't gain life" or "can't lose life" effect stops one of `evs`, the changes of life
    /// of one exchange (CR 119.7, 119.8, 701.12a).
    fn life_barred<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        evs: &[Event],
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        // A view stall is a counted `Capacity::View` stall (D5, #481).
        let pcx = &mut self.work.derive;
        repl_index::refresh_only(&*g, d, &pcx.prog, &mut pcx.work).map_err(derive_err(pc))?;
        let idx = repl_index::read(&*d).map_err(derive_err(pc))?;
        let ch = d.view();
        for ev in evs {
            let cand = replace::probe(g, pcx.prog, &idx, &ch, ev, &repl_index::EMPTY, &[]);
            // Engine point (CR 119.7, 119.8): wrong, a half the "can't" stops
            // leaves the other half to happen.
            if !repl_index::is_empty(&cand)
                && replace::narrow(&idx, &cand).1
                && !gx_state::mutant::on("exchange-half-happens")
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `EXCHANGE_LIFE` of a seat and a permanent (CR 701.12g): the seat's total becomes the power or
    /// the toughness, by a gain or a loss, and the named register says whether the exchange is made;
    /// the routine then sets the size to the old total. Nothing where the permanent has left (CR
    /// 701.12a) or the total can't change so.
    pub(in crate::exec) fn exchange_life_for<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &super::Routine<'_>,
        ins: &gx_prog::op::Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (op, [a, b, c]) = (ins.op, ins.args);
        let (done, toughness) = gx_prog::op::life_for::unpack(Self::imm(c));
        let done = Arg::Reg(done);
        self.set(done, 0);
        let (Some(s), Some(o)) = (self.val(routine, a, pc, op)?, self.val(routine, b, pc, op)?)
        else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        self.pull_chars(g, d, pc)?;
        let bf = gx_state::zone::battlefield(g.regions().n);
        let there = live(g, o)
            .filter(|&si| g.regions().slots.get(si).is_some_and(|x| x.zone == bf))
            .and_then(|si| gx_view::chars::get(&d.view(), si));
        let Some(e) = there.filter(|_| !departed(g, s) && !exchange_ignored()) else {
            return Ok(());
        };
        let to = i64::from(gx_view::chars::size_of(&e, toughness));
        let life = (g.regions().seats.get(usize::from(s))).map_or(0, |t| i64::from(t.life));
        let source = self.ctx_of(gx_prog::op::Ctx::Source);
        let n = u32::try_from((to - life).unsigned_abs()).unwrap_or(u32::MAX);
        let ev = if to > life {
            Event::gain_life(0, s, n, source)
        } else {
            Event::lose_life(0, s, n, source)
        };
        if n != 0 && self.life_barred(g, d, &[ev], pc)? {
            return Ok(());
        }
        self.set(done, 1);
        if n != 0 {
            self.stage(ev, pc)?;
        }
        Ok(())
    }

    /// `LOSE_GAME` (CR 104.3, 800.4a; #423): the seat's `SeatLeaves` (cause
    /// `LOSE`) and the tail-owed bit are rows of the op's batch
    /// (`control::leave::stage_first`), and nothing of the departure:
    /// `control::step` runs it once the op's batch is done, for the seats
    /// whose left flag is then set, and `GameOver` follows its last batch
    /// when one seat or none is left (CR 104.2a, 104.4a). A seat a "can't
    /// lose the game" effect protects does not lose, so nothing of the
    /// departure is staged (CR 101.2, 104.3e, 614.17c), and a `SeatLeaves` a
    /// replacement drops ceases nothing. A seat already gone, or already
    /// leaving in this batch, or a game already over, is nothing.
    pub(in crate::exec) fn lose_game<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        s: u8,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (left, flags) = {
            let r = g.regions();
            let at = |i: usize| r.header.seat_fields.get(i).copied().unwrap_or(0);
            (u32::from(at(LEFT_AT)), at(FLAGS_AT))
        };
        let me = 1u32 << loser(g, s);
        // Engine point (CR 104.3e): wrong, a lose-the-game effect makes its seat win.
        if gx_state::mutant::on("lose-effect-wins") && flags & verify::GAME_OVER == 0 {
            return self.stage(Event::new(K::GameOver, 0).with_b(me), pc);
        }
        let (done, rest) = self
            .work
            .staged
            .split_at_mut(self.staged.min(self.work.staged.len()));
        let leaving = |e: &Event| e.event_kind() == Some(K::SeatLeaves) && e.b & me != 0;
        if flags & verify::GAME_OVER != 0 || left & me != 0 || done.iter().any(leaving) {
            return Ok(());
        }
        // The `SeatLeaves` row `stage_first` stages, probed before it: a
        // replacement that drops it would leave the tail-owed bit set beside
        // nothing to owe.
        let pcx = &mut self.work.derive;
        repl_index::refresh_only(&*g, d, &pcx.prog, &mut pcx.work).map_err(derive_err(pc))?;
        // `stage_first` reads nothing; `chars` is pulled here so a view stall
        // is counted as one (D5, #481).
        pcx.pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(derive_err(pc))?;
        let leaves = Event::new(K::SeatLeaves, 0)
            .with_b(me)
            .with_cause(gx_state::event::emit::leave_cause::LOSE);
        let idx = repl_index::read(&*d).map_err(derive_err(pc))?;
        let cand = replace::probe(
            g,
            self.work.derive.prog,
            &idx,
            &d.view(),
            &leaves,
            &repl_index::EMPTY,
            &[],
        );
        if !repl_index::is_empty(&cand) {
            if replace::narrow(&idx, &cand).1 {
                // CR 101.2, 614.17c: the seat can't lose; nothing happens.
                return Ok(());
            }
            // An "instead" replacement of a loss would need the departure
            // to wait for its choice; none exists today (only "can't"
            // entries carry `qual::LOST`), so it fails loudly here rather
            // than commit half a departure.
            return Err(ExecError::Unsupported(Opcode::LoseGame));
        }
        // One `TailOwed` 1 per batch: an earlier `LOSE_GAME` of it may have
        // staged it.
        let marked = flags & verify::TAIL_OWED != 0
            || done.iter().any(|e| e.event_kind() == Some(K::TailOwed));
        let n = crate::control::leave::stage_first(me as u8, !marked, rest)
            .map_err(|_| ExecError::Staging(pc))?;
        self.staged += n;
        Ok(())
    }
}

/// Whether seat `s` has left the game, so a life total set or exchanged
/// leaves it alone (CR 800.4i). Engine point: wrong, a departed seat's life
/// is set or exchanged.
fn departed<G: EmitStore + ?Sized>(g: &mut G, s: u8) -> bool {
    each::left(g, s) && !gx_state::mutant::on("departed-life-set-or-exchanged")
}

/// The seat after seat `s` in seat order (a wrong engine's misread seat).
fn next_seat<G: EmitStore + ?Sized>(g: &mut G, s: u8) -> u8 {
    ((usize::from(s) + 1) % super::super::seats(g).max(1)) as u8
}

/// The seat a loss of seat `s` makes leave (CR 104.5).
fn loser<G: EmitStore + ?Sized>(g: &mut G, s: u8) -> u8 {
    // Engine point (CR 104.5): wrong, the seat after the loser leaves.
    if gx_state::mutant::on("loss-leaves-next-seat") {
        next_seat(g, s)
    } else {
        s
    }
}

/// Every seat still in the game, as a winner mask (a wrong engine's draw).
fn every_seat_left<G: EmitStore + ?Sized>(g: &mut G) -> u32 {
    let all = (1u32 << super::super::seats(g)) - 1;
    let left = g
        .regions()
        .header
        .seat_fields
        .get(LEFT_AT)
        .copied()
        .unwrap_or(0);
    all & !u32::from(left)
}

/// The winner mask of a `WIN_GAME` for seat `s` (CR 104.2b).
fn win_mask<G: EmitStore + ?Sized>(g: &mut G, s: u8) -> u32 {
    // Engine point (CR 104.2): wrong, the seat after the named one wins.
    if gx_state::mutant::on("win-goes-to-next-seat") {
        return 1 << next_seat(g, s);
    }
    // Engine point (CR 104.2b): wrong, the effect ends the game as a draw.
    if gx_state::mutant::on("win-effect-is-a-draw") {
        return 0;
    }
    1 << s
}

/// Engine point (CR 701.12, 701.12c): wrong, no exchange of a life total is done.
fn exchange_ignored() -> bool {
    gx_state::mutant::on("exchange-life-ignored")
}
