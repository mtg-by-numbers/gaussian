//! `gx-scenario::run::engine::mutant::cr2_damage`: the wrong engines of the
//! damage lane (CR 120.4a, 701.14a). Only this group's hook runs while its
//! mutation is active.

use super::hooks::Hooks;
use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;

group! {
    Cr2Damage;
    /// The excess is the whole amount, not the part above lethal damage
    /// (CR 120.4a).
    ExcessIsTheWholeAmount,
    /// A `FIGHT_EACH` does nothing: the tokens made to fight never deal or
    /// take damage (CR 701.14a).
    FightEachNeverFights,
    /// Each token fights another of the tokens, not one of the creatures
    /// (CR 701.14a: "a different one of those creatures").
    FightEachPairsTheTokens,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::ExcessIsTheWholeAmount, &["120.4a"])];

/// This group's claim-scoped wrong engines: each fails only the one scenario
/// that builds the tokens a fight pairs, not the other scenarios citing 701.14a.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FightEachNeverFights,
        &["701.14a"],
        &["each-created-beast-fights-a-different-creature"],
    ),
    (
        M::FightEachPairsTheTokens,
        &["701.14a"],
        &["each-created-beast-fights-a-different-creature"],
    ),
];

impl Hooks for M {
    fn regs<G: Layout>(self, _g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        if self == M::ExcessIsTheWholeAmount && code == Opcode::DealDamageExcess {
            regs[2] = regs[2].saturating_mul(2);
        }
        regs
    }

    /// [`M::FightEachNeverFights`]: `FIGHT_EACH` becomes a set clear of the
    /// same length. [`M::FightEachPairsTheTokens`]: `FIGHT_EACH s0, s1` reads
    /// the token set twice.
    fn text(self, t: &str) -> Option<String> {
        match self {
            M::FightEachNeverFights => Some(t.replace("FIGHT_EACH s0, s1", "SET_OP s1, s1, #0")),
            M::FightEachPairsTheTokens => Some(t.replace("FIGHT_EACH s0, s1", "FIGHT_EACH s0, s0")),
            M::ExcessIsTheWholeAmount => None,
        }
    }
}
