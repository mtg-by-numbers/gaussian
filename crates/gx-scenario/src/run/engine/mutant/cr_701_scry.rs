//! `gx-scenario::run::engine::mutant::cr_701_scry`: deliberately wrong engines
//! for CR 701.22 and 701.22a (scry looks at the top N cards, puts any number on
//! the bottom and the rest on top). Scry 0 is an engine point in
//! `cr_701_action_points`. Only this group's hooks run while one of its
//! mutations is active.

use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;

group! {
    Cr701Scry;
    /// A `SCRY` instruction does nothing: no cards are looked at and no choice
    /// is posed (CR 701.22, 701.22a).
    ScryIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ScryIgnored, &["701.22", "701.22a"]),
];

/// The wrong compile a real card's scry gets (`gx-compile::routine::library`).
pub const fn compile_toggle(m: M) -> Option<&'static str> {
    match m {
        M::ScryIgnored => Some("scry-ignored"),
    }
}

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, _g: &mut Game<G>, code: Opcode, _regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::ScryIgnored if code == Opcode::Scry => Some(1),
            _ => None,
        }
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
        }
    }
}
