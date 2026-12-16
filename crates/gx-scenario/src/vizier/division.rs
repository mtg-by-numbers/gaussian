//! `gx-scenario::vizier::division`: the corpus's `choose ... = division [...]`
//! answer at a divided trigger or spell (CR 601.2d, 603.3d), translated to the
//! engine's target and share picks.

use super::Driver;
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Target;

impl Driver<'_> {
    /// `choose for $x choice N = division [T:n, ...]` at a divided trigger's
    /// (or spell's) open target stage: the targets in the order written, then
    /// each share the engine asks for (CR 601.2d, 603.3d).
    pub(super) fn choose_division(
        &mut self,
        by: usize,
        shares: &[(Target, u32)],
    ) -> Result<(), Refusal> {
        let open = |d: &mut Self| {
            d.pending_choice()
                .map(|p| p.filter(|p| p.topic == "target"))
        };
        if open(self)?.is_none() {
            return Err(Refusal::illegal("no divided targets are open"));
        }
        for (t, _) in shares {
            let t = self.target(t)?;
            self.apply(by, Verb::Choose, vec![Arg::Word("target".into()), t])?;
        }
        if open(self)?.is_some_and(|p| p.done) {
            self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
        }
        for &(_, n) in shares {
            let asking = self
                .pending_choice()?
                .is_some_and(|p| p.topic == "announce" && !p.mode);
            if !asking {
                break;
            }
            self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(n))])?;
        }
        Ok(())
    }
}
