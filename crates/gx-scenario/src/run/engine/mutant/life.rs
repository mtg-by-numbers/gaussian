//! `gx-scenario::run::engine::mutant::life`: the mutations of life totals (CR 119.3, 119.5, 800.4i).
//! A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use core::mem::offset_of;
use gx_prog::op::Opcode;
use gx_state::event::Event;
use gx_state::store::d13_multiplayer::SeatHeader;

group! {
    Life;
    /// A life gain or loss changes no life total; its event still happens (CR 119.3).
    LifeUnchanged,
    /// Setting a life total writes it, with no loss or gain event (CR 119.5).
    SetLifeSilent,
    /// A departed seat's life total still moves: a life gain or loss on a seat that left the game happens (CR 800.4i).
    DepartedLifeMoves,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::LifeUnchanged, &["119.3"]),
    (M::SetLifeSilent, &["119.5"]),
    (M::DepartedLifeMoves, &["800.4i"]),
];

impl<G: Layout> Game<G> {
    /// Runs an `op` the mutation replaces: `Some` when it did, instead of `exec`.
    pub(in crate::run::engine) fn mutate_op(&mut self, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        match (self.mutation, code) {
            (Mutation::SetLifeSilent, Opcode::SetLife) => {
                let seat = usize::try_from(regs[0]).ok()?;
                let life = regs[1] as i32;
                self.set_life(seat, life);
                Some(1)
            }
            (Mutation::DepartedLifeMoves, Opcode::GainLife | Opcode::LoseLife) => {
                let s = u8::try_from(regs[0]).ok()?;
                if s >= self.seats || s >= 8 {
                    return None;
                }
                let left = self
                    .g
                    .regions()
                    .seat_fields
                    .get(offset_of!(SeatHeader, left))
                    .copied()
                    .unwrap_or(0);
                let n = regs[1] as i32;
                if left & (1u8 << s) == 0 || n <= 0 {
                    return None;
                }
                let ev = if code == Opcode::GainLife {
                    Event::gain_life(0, s, n as u32, 0)
                } else {
                    Event::lose_life(0, s, n as u32, 0)
                };
                self.emit(ev).ok()?;
                Some(1)
            }
            _ => None,
        }
    }

    /// After an `op`, under `LifeUnchanged`, every life total is put back.
    pub(super) fn life_after(&mut self, b: &Before) {
        if self.mutation == Mutation::LifeUnchanged && !b.decided {
            for (s, l) in self.g.regions().seats.iter_mut().zip(&b.lives) {
                s.life = *l;
            }
        }
    }
}
