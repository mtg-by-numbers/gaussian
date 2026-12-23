//! `gx-scenario::vizier::exert`: the exert answers of a declaration of
//! attackers ([docs/compliance.md](../../../../docs/compliance.md#driving)).
//!
//! The engine asks each attacker that may be exerted in turn (CR 508.1g,
//! 701.43d); the suite names only the ones that are.

use super::Driver;
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList};

impl Driver<'_> {
    /// Answers the open exert questions with `picks`, the attackers `by`
    /// exerts: yes for a named one, no for another. `false` when no exert is
    /// asked, no creature is named, or the questions end before every named
    /// attacker was asked.
    pub(super) fn answer_exert(
        &mut self,
        at: usize,
        by: usize,
        picks: &PickList,
    ) -> Result<bool, Refusal> {
        let PickList::Targets(named) = picks else {
            return Ok(false);
        };
        let mut left = self.object_slots(named);
        if left.is_empty() {
            return Ok(false);
        }
        while !left.is_empty() {
            let Some(asked) = self.pending_choice()?.and_then(|p| p.exert) else {
                return Ok(false);
            };
            let yes = left.contains(&asked);
            if !yes && self.exerted_later(at, asked) {
                return Err(Refusal::unsupported(
                    "action:exert-order",
                    "exert answers in another order than the attackers",
                ));
            }
            left.retain(|&s| s != asked);
            let word = if yes { "yes" } else { "no" };
            self.apply(by, Verb::Choose, vec![Arg::Word(word.into())])?;
        }
        Ok(true)
    }

    /// Whether an answer that follows the one at `at` directly names `slot`.
    fn exerted_later(&mut self, at: usize, slot: usize) -> bool {
        let case = self.case;
        case.actions[at + 1..]
            .iter()
            .map_while(|a| match a {
                Act::ChooseMany {
                    picks: PickList::Targets(named),
                    ..
                } => Some(named),
                _ => None,
            })
            .any(|named| self.object_slots(named).contains(&slot))
    }
}
