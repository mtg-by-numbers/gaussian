//! `gx-scenario::vizier::left`: the order of one card left over from a look at
//! a library ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::Zone;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, Target};

impl Driver<'_> {
    /// Whether `named` is one card at the top or the bottom of a library and
    /// the engine asks nothing: "the rest in any order" of one card has one
    /// order (CR 608.2d), so there is nothing left to answer. So have cards that
    /// were shuffled into it since: any order of them is the same (CR 701.24a).
    pub(super) fn left_in_library(&mut self, by: usize, named: &[Target]) -> Result<bool, Refusal> {
        let looking = matches!(
            self.case.actions[..self.at].last(),
            Some(
                Act::Cast { .. }
                    | Act::Activate { .. }
                    | Act::Pass(_)
                    | Act::Choose { .. }
                    | Act::ChooseMany { .. }
                    | Act::ChooseWord { .. }
                    | Act::ChooseNumber { .. }
                    | Act::Checkpoint
            )
        );
        if named.is_empty() || !looking || !self.at_priority()? {
            return Ok(false);
        }
        if self.put_in_one_order(by, named)? {
            return Ok(true);
        }
        let slots = self.object_slots(named);
        let &[slot] = slots.as_slice() else {
            return Ok(false);
        };
        let read = self.read()?;
        Ok(read.zones.iter().filter(|z| z.0 == Zone::Library).any(|z| {
            [z.2.first(), z.2.last()]
                .into_iter()
                .flatten()
                .any(|o| o.slot == slot)
        }))
    }

    /// Whether `by`'s list is of cards put into a library since the last action that is no answer, where
    /// nothing asked in which order: it is one card, or distinct cards that were each shuffled into the
    /// library.
    pub(super) fn put_in_one_order(
        &mut self,
        by: usize,
        named: &[Target],
    ) -> Result<bool, Refusal> {
        if !self.at_priority()? {
            return Ok(false);
        }
        let since = self.auto_choice.offers.log;
        if let [Target::Object(_)] = named {
            return Ok(matches!(
                self.object_slots(named).as_slice(),
                &[slot] if self.eng.put_since(slot, since)
            ));
        }
        if named.len() <= 1 {
            return Ok(false);
        }
        let slots: Vec<usize> = named
            .iter()
            .filter_map(|t| match t {
                Target::Object(alias) => {
                    let h = self.handles.get(alias.as_str())?.clone();
                    self.auto_choice
                        .offers
                        .slots
                        .iter()
                        .find_map(|(k, s)| (*k == h).then_some(*s))
                        .or_else(|| self.eng.handle_slot(&h))
                }
                Target::Player(_) => None,
            })
            .collect();
        if slots.len() != named.len() {
            return Ok(false);
        }
        let mut seen = Vec::with_capacity(slots.len());
        let unique = slots.iter().all(|s| {
            let ok = !seen.contains(s);
            seen.push(*s);
            ok
        });
        let shuffled = self.eng.shuffled_in(by, since);
        Ok(unique && slots.iter().all(|s| shuffled.contains(s)))
    }
}
