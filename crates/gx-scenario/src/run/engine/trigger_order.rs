//! `gx-scenario::run::engine::trigger_order`: the sources of the triggered
//! abilities a player is asked to order (CR 603.3b).

use super::{CoreEngine, Either, Game, Layout};
use crate::run::Refusal;
use gx_core::control::DecisionKind;
use gx_core::legal::{class, class_of};
use gx_state::store::ObjRef;

impl CoreEngine {
    /// The source slot of each ability the pending trigger-order decision
    /// offers, in the order it offers them; empty when none is pending.
    pub fn trigger_order_sources(&mut self) -> Result<Vec<usize>, Refusal> {
        match &mut self.game {
            Some(Either::N2(g)) => g.trigger_order_sources(),
            Some(Either::N4(g)) => g.trigger_order_sources(),
            Some(Either::N8(g)) => g.trigger_order_sources(),
            None => Ok(Vec::new()),
        }
    }
}

impl<G: Layout> Game<G> {
    fn trigger_order_sources(&mut self) -> Result<Vec<usize>, Refusal> {
        let Some(dec) = self
            .pending()?
            .filter(|d| d.kind == DecisionKind::TriggerOrder)
        else {
            return Ok(Vec::new());
        };
        let codes = self.legal_codes(&dec)?;
        let r = self.g.regions();
        Ok(codes
            .into_iter()
            .filter(|&c| class_of(c) == class::ORDER)
            .map(|c| {
                r.pending
                    .get((c & 0x00ff_ffff) as usize)
                    .map_or(usize::MAX, |p| usize::from(ObjRef::from_u32(p.source).slot))
            })
            .collect())
    }
}
