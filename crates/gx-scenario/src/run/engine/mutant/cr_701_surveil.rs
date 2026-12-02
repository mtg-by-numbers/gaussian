//! `gx-scenario::run::engine::mutant::cr_701_surveil`: deliberately wrong
//! engines for CR 701.25, 701.25a and 701.25c (surveil looks at the top N
//! cards, puts any number into the graveyard and the rest on top; surveil 0
//! does nothing). Only this group's hooks run while one of its mutations is
//! active.

use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;

group! {
    Cr701Surveil;
    /// A `SURVEIL` instruction does nothing: no cards are looked at and no
    /// choice is posed (CR 701.25, 701.25a).
    SurveilIgnored,
    /// `SURVEIL` with count 0 looks at 1 card instead of doing nothing
    /// (CR 701.25c).
    SurveilZeroLooks,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::SurveilIgnored, &["701.25", "701.25a"]),
    (M::SurveilZeroLooks, &["701.25c"]),
];

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, _g: &mut Game<G>, code: Opcode, _regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::SurveilIgnored if code == Opcode::Surveil => Some(1),
            _ => None,
        }
    }

    fn regs<G: Layout>(self, _g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        if self == M::SurveilZeroLooks && code == Opcode::Surveil && regs[1] == 0 {
            regs[1] = 1;
        }
        regs
    }

    fn text(self, t: &str) -> Option<String> {
        match self {
            M::SurveilIgnored => {
                let mut changed = false;
                let parts: Vec<&str> = t
                    .split(';')
                    .filter(|s| {
                        let drop = s.trim_start().starts_with("SURVEIL ");
                        changed |= drop;
                        !drop
                    })
                    .collect();
                changed.then(|| parts.join(";"))
            }
            M::SurveilZeroLooks => {
                let mut changed = false;
                let parts: Vec<String> = t
                    .split(';')
                    .map(|s| {
                        if let Some(prefix) = s.trim_end().strip_suffix(", #0")
                            && prefix.trim_start().starts_with("SURVEIL ")
                        {
                            changed = true;
                            format!("{prefix}, #1")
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
