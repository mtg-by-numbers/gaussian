//! `gx-scenario::run::engine::mutant::cr_701_search`: deliberately wrong
//! engines for CR 701.23 and 701.23a (searching a library looks through the
//! zone and offers only matching cards). Only this group's hooks run while
//! one of its mutations is active.

use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;

group! {
    Cr701Search;
    /// A `SEARCH` instruction does nothing: no library choice is posed
    /// (CR 701.23, 701.23a).
    SearchIgnored,
    /// A search's filter words are ignored: every card in the zone matches
    /// (CR 701.23a).
    SearchFilterIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::SearchIgnored, &["701.23", "701.23a"]),
    (M::SearchFilterIgnored, &["701.23a"]),
];

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, _g: &mut Game<G>, code: Opcode, _regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::SearchIgnored if code == Opcode::Search => Some(1),
            _ => None,
        }
    }

    fn text(self, t: &str) -> Option<String> {
        match self {
            M::SearchIgnored => {
                let mut changed = false;
                let parts: Vec<&str> = t
                    .split(';')
                    .filter(|s| {
                        let drop = s.trim_start().starts_with("SEARCH ");
                        changed |= drop;
                        !drop
                    })
                    .collect();
                changed.then(|| parts.join(";"))
            }
            M::SearchFilterIgnored => None,
        }
    }
}
