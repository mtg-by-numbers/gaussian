//! `gx-scenario::vizier::triggers`: `choose ... = ordered [2, 1]` for a
//! player's simultaneous triggers (CR 603.3b;
//! [docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use gx_oracle::vizier::Refusal;

impl Driver<'_> {
    /// Turns the suite's ordinals into the engine's. The suite numbers the
    /// waiting abilities by their source, the cards of `state` by alias and
    /// then what the game created; the engine by the row each waits in.
    /// Abilities of one source keep the engine's order.
    pub(super) fn trigger_ordinals(&mut self, given: &[u32]) -> Result<Vec<u32>, Refusal> {
        let sources = self
            .eng
            .trigger_order_sources()
            .map_err(|e| Refusal::fault(format!("reading the waiting triggers: {e}")))?;
        if sources.len() != given.len() {
            return Ok(given.to_vec());
        }
        let mut alias = |slot: usize| {
            self.handles
                .iter()
                .find(|(_, h)| self.eng.handle_slot(h) == Some(slot))
                .map(|(a, _)| a.clone())
                .filter(|a| self.case.cards.iter().any(|c| c.alias == *a))
        };
        let mut rows: Vec<((bool, Option<String>), u32)> = Vec::new();
        for (i, &slot) in sources.iter().enumerate() {
            let named = alias(slot);
            rows.push(((named.is_none(), named), i as u32 + 1));
        }
        rows.sort();
        Ok(given
            .iter()
            .map(|&n| {
                (n as usize)
                    .checked_sub(1)
                    .and_then(|i| rows.get(i))
                    .map_or(n, |r| r.1)
            })
            .collect())
    }
}
