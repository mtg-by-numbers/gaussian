//! `gx-scenario::run::engine::mutant::cr_701_scry`: deliberately wrong engines
//! for CR 701.22, 701.22a and 701.22b (scry looks at the top N cards, puts any
//! number on the bottom and the rest on top; scry 0 does nothing). Only this
//! group's hooks run while one of its mutations is active.

use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;

group! {
    Cr701Scry;
    /// A `SCRY` instruction does nothing: no cards are looked at and no choice
    /// is posed (CR 701.22, 701.22a).
    ScryIgnored,
    /// `SCRY` with count 0 looks at 1 card instead of doing nothing (CR 701.22b).
    ScryZeroLooks,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ScryIgnored, &["701.22", "701.22a"]),
    (M::ScryZeroLooks, &["701.22b"]),
];

/// The wrong compile a real card's scry gets (`gx-compile::routine::library`).
pub const fn compile_toggle(m: M) -> Option<&'static str> {
    match m {
        M::ScryIgnored => Some("scry-ignored"),
        M::ScryZeroLooks => None,
    }
}

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, _g: &mut Game<G>, code: Opcode, _regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::ScryIgnored if code == Opcode::Scry => Some(1),
            _ => None,
        }
    }

    fn regs<G: Layout>(self, _g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        if self == M::ScryZeroLooks && code == Opcode::Scry && regs[1] == 0 {
            regs[1] = 1;
        }
        regs
    }

    fn text(self, t: &str) -> Option<String> {
        match self {
            M::ScryIgnored => {
                let mut changed = false;
                let parts: Vec<&str> = t
                    .split(';')
                    .filter(|s| {
                        let drop = s.trim_start().starts_with("SCRY ");
                        changed |= drop;
                        !drop
                    })
                    .collect();
                changed.then(|| parts.join(";"))
            }
            M::ScryZeroLooks => {
                let mut changed = false;
                let parts: Vec<String> = t
                    .split(';')
                    .map(|s| {
                        if s.trim_start().starts_with("SCRY ") && s.contains(", #0,") {
                            changed = true;
                            s.replacen(", #0,", ", #1,", 1)
                        } else {
                            s.to_string()
                        }
                    })
                    .collect();
                changed.then(|| parts.join(";"))
            }
        }
    }
}
