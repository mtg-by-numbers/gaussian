//! `gx-scenario::run::engine::mutant::cr_608_copy_token`: deliberately wrong
//! engines for CR 608.3f and 707.10f (a resolving copy of a permanent spell
//! becomes a token). Only this group's hooks run while one of its mutations is
//! active.

use super::{Before, hooks::Hooks};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, status};
use std::any::Any;

group! {
    Cr608CopyToken;
    /// A copy of a permanent spell that resolves keeps its copy status and is no token, CR 608.3f.
    CopyKeepsSpellStatus,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::CopyKeepsSpellStatus, &["608.3f", "707.10f"])];

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::CopyKeepsSpellStatus {
            return Ok(());
        }
        let n = g.n();
        let stack = zone::stack(n);
        let bf = zone::battlefield(n);
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if old.zone == stack && old.status & status::COPY != 0 && now.zone == bf {
                g.write_slot(i, |s| s.status &= !status::TOKEN);
            }
        }
        Ok(())
    }
}
