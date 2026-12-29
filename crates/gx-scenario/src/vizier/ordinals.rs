//! `gx-scenario::vizier::ordinals`: a number that answers a pick of objects
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)). The suite
//! numbers the objects on offer from 1: the cards of `state` by alias, then
//! what the game created in the order of its slots.

use super::Driver;
use crate::dsl::Arg;
use crate::run::engine::{EntryAsk, PendingChoice, ckind};
use gx_core::legal::operand::OBJECT_BASE;
use gx_oracle::vizier::Refusal;

/// The object slot the choice `code` names at `p`; `None` for a player.
pub(super) fn slot_of(p: &PendingChoice, code: u32) -> Option<usize> {
    let slot = if p.topic == "library" {
        Some(code)
    } else {
        code.checked_sub(OBJECT_BASE)
    };
    slot.and_then(|s| usize::try_from(s).ok())
}

/// Whether `p` asks what a permanent enters as a copy of (CR 614.12a, 707.9):
/// `0` for none, then objects. A list of creature types counts on from `0`.
pub(super) fn copies_on_entry(p: &PendingChoice) -> bool {
    p.topic == "plain"
        && p.ckind == Some(ckind::ENTRY)
        && matches!(p.choices.as_slice(), [0, of @ ..] if !of.is_empty()
            && of.iter().all(|&c| c >= OBJECT_BASE))
}

/// Whether `p` offers the object in `slot`.
pub(super) fn offers(p: &PendingChoice, slot: usize) -> bool {
    p.choices.iter().any(|&c| slot_of(p, c) == Some(slot))
}

/// Whether `p` asks what a permanent's entry is paid with: the objects count on from 1 for
/// nothing (CR 614.12a).
pub(super) fn priced(p: &PendingChoice) -> bool {
    p.done && p.entry == Some(EntryAsk::Price)
}

impl Driver<'_> {
    /// The `state` alias of the object in `slot`.
    pub(super) fn state_alias(&mut self, slot: usize) -> Option<String> {
        let eng = &mut self.eng;
        self.handles
            .iter()
            .filter(|(a, _)| self.case.cards.iter().any(|c| c.alias == **a))
            .find(|(_, h)| eng.handle_slot(h) == Some(slot))
            .map(|(a, _)| a.clone())
    }

    /// The choices of an object pick in the suite's order; `None` when `p`
    /// is no pick of objects alone.
    pub(super) fn suite_order(&mut self, p: &PendingChoice) -> Option<Vec<u32>> {
        let copy = copies_on_entry(p);
        if !copy && !matches!(p.topic, "permanent" | "hand" | "library") || p.options.is_some() {
            return None;
        }
        let mut rows = Vec::with_capacity(p.choices.len());
        for &code in &p.choices[usize::from(copy)..] {
            let slot = slot_of(p, code)?;
            let alias = self.state_alias(slot);
            rows.push((alias.is_none(), alias, slot, code));
        }
        rows.sort();
        Some(rows.into_iter().map(|r| r.3).collect())
    }

    /// The engine's places, from 1, of the objects a list of numbers names at the open pick:
    /// the list counts them in the same order as a single number does.
    pub(super) fn offered_ordinals(&mut self, given: &[u32]) -> Result<Vec<u32>, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(given.to_vec());
        };
        let Some(order) = self.suite_order(&p) else {
            return Ok(given.to_vec());
        };
        let skip = u32::from(priced(&p));
        let place = |n: u32| {
            let n = n.checked_sub(skip)?;
            let code = order.get(n.checked_sub(1)? as usize)?;
            let at = p.choices.iter().position(|c| c == code)?;
            u32::try_from(at + 1).ok()
        };
        // A number past the list stays as it is, for the pick to refuse.
        Ok(given.iter().map(|&n| place(n).unwrap_or(n)).collect())
    }

    /// The answer the suite's number `n` gives at a pick of objects, with the
    /// slot it names: `Ok(None)` when `p` is none. The number after the last
    /// card ends an optional look at a library (CR 701.22a, 701.25a); any other that names
    /// no object is illegal.
    pub(super) fn object_ordinal(
        &mut self,
        p: &PendingChoice,
        n: i64,
    ) -> Result<Option<(Arg, Option<usize>)>, Refusal> {
        let Some(order) = self.suite_order(p) else {
            return Ok(None);
        };
        let nothing = priced(p);
        if nothing && n == 1 {
            return Ok(Some((Arg::Word("done".into()), None)));
        }
        let i = usize::try_from(n).ok();
        let i = i.and_then(|n| n.checked_sub(1 + usize::from(nothing)));
        if p.topic == "library" && p.done && i == Some(order.len()) {
            return Ok(Some((Arg::Word("done".into()), None)));
        }
        i.and_then(|i| order.get(i))
            .map(|&code| Some((Arg::Int(i64::from(code)), slot_of(p, code))))
            .ok_or_else(|| Refusal::illegal(format!("no object {n} of {} on offer", order.len())))
    }
}
