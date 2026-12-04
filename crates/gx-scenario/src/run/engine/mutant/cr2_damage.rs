//! `gx-scenario::run::engine::mutant::cr2_damage`: the wrong engine of the
//! excess-damage lane (CR 120.4a). Only this group's hook runs while its
//! mutation is active.

use super::hooks::Hooks;
use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;

group! {
    Cr2Damage;
    /// The excess is the whole amount, not the part above lethal damage
    /// (CR 120.4a).
    ExcessIsTheWholeAmount,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::ExcessIsTheWholeAmount, &["120.4a"])];

impl Hooks for M {
    fn regs<G: Layout>(self, _g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        if self == M::ExcessIsTheWholeAmount && code == Opcode::DealDamageExcess {
            regs[2] = regs[2].saturating_mul(2);
        }
        regs
    }
}
