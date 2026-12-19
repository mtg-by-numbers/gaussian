//! `gx-scenario::run::engine::mutant::cr_701_surveil`: deliberately wrong
//! engines for CR 701.25 and 701.25a (surveil looks at the top N cards, puts
//! any number into the graveyard and the rest on top). Surveil 0 is an engine
//! point in `cr_701_action_points`. Only this group's hooks run while one of
//! its mutations is active.

use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;

group! {
    Cr701Surveil;
    /// A `SURVEIL` instruction does nothing: no cards are looked at and no
    /// choice is posed (CR 701.25, 701.25a).
    SurveilIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::SurveilIgnored, &["701.25", "701.25a"]),
];

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, _g: &mut Game<G>, code: Opcode, _regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::SurveilIgnored if code == Opcode::Surveil => Some(1),
            _ => None,
        }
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
        }
    }
}
