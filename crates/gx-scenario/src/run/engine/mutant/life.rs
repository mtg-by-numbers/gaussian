//! `gx-scenario::run::engine::mutant::life`: the mutations of life totals (CR 119.3, 119.5, 800.4i)
//! and of a prevented loss (CR 101.2).
//! A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use core::mem::offset_of;
use gx_prog::op::Opcode;
use gx_state::event::{Event, EventKind as K};
use gx_state::store::d13_multiplayer::SeatHeader;

group! {
    Life;
    /// A life gain or loss changes no life total; its event still happens (CR 119.3).
    LifeUnchanged,
    /// Setting a life total writes it, with no loss or gain event (CR 119.5).
    SetLifeSilent,
    /// A departed seat's life total still moves: a life gain or loss on a seat that left the game happens (CR 800.4i).
    DepartedLifeMoves,
    /// A departed seat's life total reads 0 instead of last-known life (CR 800.4i).
    DepartedLifeReadsZero,
    /// `LOSE_GAME` on a seat a "can't lose" effect protects still ends the
    /// game, every other live seat winning: the half-departure the op once
    /// committed (CR 101.2).
    PreventedLossStillEnds,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::LifeUnchanged, &["119.3"]),
    (M::SetLifeSilent, &["119.5"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DepartedLifeMoves,
        &["800.4i"],
        &["a-departed-seat-gains-no-life"],
    ),
    (
        M::DepartedLifeReadsZero,
        &["800.4i"],
        &["a-departed-seat-reports-last-known-life"],
    ),
    (
        M::PreventedLossStillEnds,
        &["101.2"],
        &["a-seat-that-cannot-lose-keeps-everything"],
    ),
];

impl Mutation {
    /// A routine's text as this group's mutation reads it: under
    /// `DepartedLifeReadsZero`, a `GET` of `prop::LIFE` (`#6`) on the
    /// departed seat (`r0` loaded with `#1`) reads `0` instead of its
    /// last-known life total (CR 800.4i).
    pub(in crate::run::engine) fn life_text(self, t: &str) -> Option<String> {
        if self == Self::DepartedLifeReadsZero && t.contains("LOAD r0, #1; GET r1, r0, #6;") {
            Some(t.replace("GET r1, r0, #6", "LOAD r1, #0"))
        } else {
            None
        }
    }
}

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
                    .header.seat_fields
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
            (Mutation::PreventedLossStillEnds, Opcode::LoseGame) => {
                let s = u8::try_from(regs[0]).ok()?;
                if s >= self.seats || s >= 8 {
                    return None;
                }
                let left = self
                    .g
                    .regions()
                    .header
                    .seat_fields
                    .get(offset_of!(SeatHeader, left))
                    .copied()
                    .unwrap_or(0);
                let all = ((1u16 << self.seats) - 1) as u8;
                let mask = all & !left & !(1u8 << s);
                self.emit(Event::new(K::GameOver, 0).with_b(u32::from(mask)))
                    .ok()?;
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
