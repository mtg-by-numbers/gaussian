//! `gx-scenario::vizier::triggers`: `choose ... = ordered [2, 1]` for a
//! player's simultaneous triggers (CR 603.3b;
//! [docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use super::drive::PASSES;
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Act;

impl Driver<'_> {
    /// Turns the suite's ordinals into the engine's. The suite numbers the
    /// waiting abilities by their source: as the case declares them where the
    /// blocks just declared set them off, then the cards of
    /// `state` by alias, those that have changed zones last, then what the game created; the engine by the row
    /// each waits in.
    /// Abilities of one source keep the engine's order.
    pub(super) fn trigger_ordinals(&mut self, given: &[u32]) -> Result<Vec<u32>, Refusal> {
        let sources = self
            .eng
            .trigger_order_sources()
            .map_err(|e| Refusal::fault(format!("reading the waiting triggers: {e}")))?;
        if sources.len() != given.len() {
            return Ok(given.to_vec());
        }
        let pumps = self
            .eng
            .trigger_order_pumps()
            .map_err(|e| Refusal::fault(format!("reading the waiting triggers: {e}")))?;
        let declared = self.declared_order()?;
        let stayed = self.stayed()?;
        let mut alias = |slot: usize| {
            self.handles
                .iter()
                .find(|(_, h)| self.eng.handle_slot(h) == Some(slot))
                .map(|(a, _)| a.clone())
                .filter(|a| self.case.cards.iter().any(|c| c.alias == *a))
        };
        let mut rows: Vec<((usize, bool, String, bool), u32)> = Vec::new();
        for (i, &slot) in sources.iter().enumerate() {
            let named = alias(slot);
            let place = (named.as_ref())
                .and_then(|a| declared.iter().position(|d| d == a))
                .unwrap_or(declared.len());
            // `~` sorts after every alias: what the game created comes last.
            let moved = (named.as_ref()).is_some_and(|a| !stayed.contains(a));
            let name = named.unwrap_or_else(|| "~".into());
            let after = !pumps.get(i).copied().unwrap_or(false);
            rows.push(((place, moved, name, after), i as u32 + 1));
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

    /// The cards of `state` still in the zone they began in: another one is a new object since
    /// (CR 400.7).
    fn stayed(&mut self) -> Result<Vec<String>, Refusal> {
        use crate::dsl::Zone as Now;
        use gx_oracle::vizier::case::Zone as Began;
        let read = self.read()?;
        let mut out = Vec::new();
        for c in &self.case.cards {
            let began = match c.zone {
                Began::Library => Now::Library,
                Began::Hand => Now::Hand,
                Began::Graveyard => Now::Graveyard,
                Began::Battlefield => Now::Battlefield,
                Began::Exile => Now::Exile,
                Began::Command => Now::Command,
            };
            let slot = (self.handles.get(&c.alias)).and_then(|h| self.eng.handle_slot(h));
            let zones = read.zones.iter().filter(|z| z.0 == began);
            if slot.is_some_and(|s| zones.flat_map(|z| &z.2).any(|o| o.slot == s)) {
                out.push(c.alias.clone());
            }
        }
        Ok(out)
    }

    /// Puts the waiting abilities on the stack in the order `ordinals`, the
    /// engine's own; `false` when no order is asked. A targeted one asks its
    /// targets before the next is put (CR 603.3b, 603.3d), so what is not
    /// placed yet is held for [`Self::place_waiting`].
    pub(super) fn order_waiting(&mut self, by: usize, ordinals: &[u32]) -> Result<bool, Refusal> {
        let waiting = self.waiting()?;
        if waiting < 2 {
            return Ok(false);
        }
        let mut seen: Vec<u32> = ordinals.to_vec();
        seen.sort_unstable();
        if !(1..=waiting as u32).eq(seen.iter().copied()) {
            return Err(Refusal::illegal("not an order of the waiting abilities"));
        }
        self.order = Some((by, ordinals.to_vec()));
        self.place_waiting()?;
        Ok(true)
    }

    fn waiting(&mut self) -> Result<usize, Refusal> {
        self.eng
            .trigger_order_sources()
            .map(|s| s.len())
            .map_err(|e| Refusal::fault(format!("reading the waiting triggers: {e}")))
    }

    /// Places the next of the ordered abilities as long as an order is asked.
    /// The last goes without a question.
    pub(super) fn place_waiting(&mut self) -> Result<(), Refusal> {
        for _ in 0..PASSES {
            let Some((by, left)) = self.order.clone() else {
                return Ok(());
            };
            let waiting = self.waiting()?;
            if waiting < 2 {
                return Ok(());
            }
            if waiting != left.len() {
                self.order = None;
                return Ok(());
            }
            // The engine numbers what still waits from 1.
            let rank = |n: &u32| left.iter().filter(|m| *m <= n).count() as i64;
            let mut args = vec![Arg::Word("ordered-next".into())];
            args.extend(left.iter().map(|n| Arg::Int(rank(n))));
            self.apply(by, Verb::Choose, args)?;
            self.order = (left.len() > 2).then(|| (by, left[1..].to_vec()));
        }
        Ok(())
    }

    /// The creatures of the blocks just declared, in the order the case declares them.
    fn declared_order(&mut self) -> Result<Vec<String>, Refusal> {
        if self.read()?.step != "blockers" {
            return Ok(Vec::new());
        }
        let done = self.case.actions.get(..self.at).unwrap_or(&[]);
        let pairs = done.iter().rev().find_map(|a| match a {
            Act::Block { pairs, .. } => Some(pairs),
            _ => None,
        });
        let pair = |(a, b): &(String, String)| [a.clone(), b.clone()];
        Ok(pairs.into_iter().flatten().flat_map(pair).collect())
    }
}
