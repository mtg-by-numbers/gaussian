//! `gx-scenario::run::engine::mutant::life`: the mutations of life totals (CR 119.3, 119.5).
//! A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use gx_prog::op::Opcode;

family! {
    Life;
    /// A life gain or loss changes no life total; its event still happens (CR 119.3).
    LifeUnchanged,
    /// Setting a life total writes it, with no loss or gain event (CR 119.5).
    SetLifeSilent,
}

/// This family's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::LifeUnchanged, &["119.3"]),
    (M::SetLifeSilent, &["119.5"]),
];

impl<G: Layout> Game<G> {
    /// Runs an `op` the mutation replaces: `Some` when it did, instead of `exec`.
    pub(in crate::run::engine) fn mutate_op(&mut self, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        if self.mutation != Mutation::SetLifeSilent || code != Opcode::SetLife {
            return None;
        }
        let seat = usize::try_from(regs[0]).ok()?;
        let life = regs[1] as i32;
        self.set_life(seat, life);
        Some(1)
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
