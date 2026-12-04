//! `gx-scenario::run::engine::mutant::cr_608_target_lki`: a deliberately wrong
//! engine for CR 608.2h (a target the resolving routine moved is still read
//! as it last existed). Only this group's hooks run while one of its
//! mutations is active.

use super::{Before, hooks::Hooks};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use std::any::Any;

group! {
    Cr608TargetLki;
    /// The innermost `Resolve` frame's target LKI entries are zeroed after
    /// every step, so a resolution that stops between the capture and the
    /// read (a decision) finds no last known information (CR 608.2h).
    TargetLkiForgotten,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none run on every claim, see [`SCOPED`].
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: `TargetLkiForgotten` only breaks a resolution
/// that is suspended between the move and the read, so it kills the one
/// scenario that decides in between and no sibling citing 608.2h.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TargetLkiForgotten,
    &["608.2h"],
    &["a-target-read-after-a-decision-keeps-its-lki"],
)];

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let r = g.g.regions();
        if let Some(t) = r.target_lki_tail() {
            let end = t.at + t.n * 64;
            if let Some(bytes) = r.frames.get_mut(t.at..end) {
                bytes.fill(0);
            }
        }
        Ok(())
    }
}
