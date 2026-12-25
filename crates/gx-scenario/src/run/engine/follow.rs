//! `gx-scenario::run::engine::follow`: which of several equal cards a handle
//! names, once a shuffle permuted their slots (docs/compliance.md#driving; CR 400.7, 701.24).

use super::{Game, Layout, ext};
use crate::dsl::{Arg, Verb};
use gx_core::control::choose::departed;
use gx_state::zone;

impl<G: Layout> Game<G> {
    /// The slot that holds the handle's card now, wherever it went. A move
    /// keeps the slot (it bumps the incarnation, CR 400.7), so the setup
    /// slot still holding the card is it; after a shuffle permuted library
    /// slots (D20) the card is found by its id, and two cards sharing one
    /// (copies of a stub) are then ambiguous: no answer.
    pub(super) fn follow(&mut self, h: &str) -> Option<usize> {
        if self.pinned_handles.contains(h) {
            return self.live_slot(h);
        }
        let b = self.bound(h)?;
        if b.obj.incarnation == ext::AWAITED {
            return None;
        }
        let r = self.g.regions();
        let held =
            |i: usize| !zone::bit(r.free, i) && r.slots.get(i).is_some_and(|s| s.card == b.card);
        let at = usize::from(b.obj.slot);
        if held(at) {
            return Some(at);
        }
        let all: Vec<usize> = (0..r.slots.len()).filter(|&i| held(i)).collect();
        self.unclaimed(h, &all)
    }

    /// The slot a choice names `h` by: its object's, or, at a choice of a source of damage,
    /// the slot that stands for a source that is gone (CR 609.7a).
    pub(super) fn chosen_slot(&mut self, h: &str) -> Option<usize> {
        if let Some(slot) = self.live_slot(h) {
            return Some(slot);
        }
        let old = self.bound(h)?.obj;
        let r = self.g.regions_ref();
        let read = r.into();
        let stands = |&i: &u16| departed::shown(&read, i).is_some_and(|d| d.obj == old);
        match (0..r.slots.len() as u16).find(stands) {
            Some(i) => Some(usize::from(i)),
            // A copy has the card of what it copies: the one that is still there, under a handle of its
            // own, is not the one that is gone.
            None => {
                let at = self.follow(h)?;
                let mut others: Vec<String> = self.handles.keys().cloned().collect();
                others.retain(|o| o != h && !self.pinned_handles.contains(o));
                (!others.iter().any(|o| self.live_slot(o) == Some(at))).then_some(at)
            }
        }
    }

    /// Whether `args` name, for a choice, a handle whose object was there and is gone (CR 111.7).
    pub(super) fn gone_choice(&mut self, verb: Verb, args: &[Arg]) -> bool {
        let (Verb::Choose, [Arg::Word(w), Arg::Handle(h)]) = (verb, args) else {
            return false;
        };
        w == "choose"
            && self
                .bound(h)
                .is_some_and(|b| b.obj.incarnation != ext::AWAITED)
            && self.chosen_slot(h).is_none()
    }

    /// The one candidate slot no other handle of the same card claims: a card
    /// moved by a search keeps its slot (CR 400.7), so the slot an equal
    /// sibling's handle still holds is that sibling, and the card left over is
    /// this handle's. Zero or several such slots: no answer.
    pub(super) fn unclaimed(&self, h: &str, cands: &[usize]) -> Option<usize> {
        if let [one] = cands {
            return Some(*one);
        }
        let card = self.handles.get(h)?.card;
        let mut free = cands.iter().copied().filter(|&i| {
            !self
                .handles
                .iter()
                .any(|(k, b)| k != h && b.card == card && usize::from(b.obj.slot) == i)
        });
        match (free.next(), free.next()) {
            (Some(i), None) => Some(i),
            _ => None,
        }
    }
}
