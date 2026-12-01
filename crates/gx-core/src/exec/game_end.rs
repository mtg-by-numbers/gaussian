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

use gx_prog::op::Opcode;
use gx_state::event::{Event, EventKind as K, verify};

use gx_view::repl_index;

use super::super::{Exec, ExecError};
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
                self.stage(Event::new(K::GameOver, 0).with_b(0), pc)
            }
            _ => {
                let Some(w) = self.val(routine, ins.args[0], pc, op)? else {
                    return Ok(());
                };
                let s = Self::seat(g, w, pc, op)?;
                let left = g
                    .regions()
                    .seat_fields
                    .get(super::super::LEFT_AT)
                    .copied()
                    .unwrap_or(0);
                // CR 104.3f: a seat that has lost wins nothing.
                if left & (1 << s) != 0 {
                    return Ok(());
                }
                // CR 104.2b: the effect's player wins; in a game of more
                // than two every other seat loses with the game's end.
                self.stage(Event::new(K::GameOver, 0).with_b(1 << s), pc)
            }
        }
    }

    /// `EXCHANGE_LIFE` (CR 701.12a, 119.5): the lower total gains and the
    /// higher loses the difference, at once. CR 119.7 and 119.8: when a
    /// "can't gain life" or "can't lose life" effect stops either half, the
    /// exchange does not happen at all, neither total changes.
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
        let bad = ExecError::Staging(pc);
        let pcx = &mut self.work.derive;
        repl_index::refresh_only(&*g, d, &pcx.prog, &mut pcx.work).map_err(|_| bad)?;
        let idx = repl_index::read(&*d).map_err(|_| bad)?;
        let ch = d.view();
        for ev in [&gain, &lose] {
            let cand = replace::probe(g, &idx, &ch, ev, &repl_index::EMPTY, &[]);
            if !repl_index::is_empty(&cand) && replace::narrow(&idx, &cand).1 {
                return Ok(());
            }
        }
        self.stage(gain, pc)?;
        self.stage(lose, pc)
    }
}
