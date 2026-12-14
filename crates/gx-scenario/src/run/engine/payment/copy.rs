//! The copy choice an entering permanent poses (CR 614.1c, 707.2): whether the
//! open decision is one, so `cancel decision` can answer none.

use super::super::{Counts, Full, Game, Layout, ScenarioTape};
use crate::run::Refusal;
use gx_core::control as ctl;
use gx_core::legal::{class, code};

impl<G: Layout> Game<G> {
    /// Whether the open decision is an entering permanent's copy choice, which
    /// lists `CHOOSE 0` as the pick of none (an Aura's host choice does not):
    /// "you may have it enter as a copy" declines with it (CR 614.1c, 707.2).
    pub(super) fn asks_copy(&mut self, dec: &ctl::Decision) -> Result<bool, Refusal> {
        if !self.listed(code(class::CHOOSE, 0))? {
            return Ok(false);
        }
        self.control(|g, d, log, env| {
            let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            Ok(cx
                .frame(dec.frame)
                .is_some_and(|f| ctl::choose::asks_host(&mut cx, f)))
        })
    }
}
