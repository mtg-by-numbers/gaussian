//! `gx-scenario::run::engine::follow`: which of several equal cards a handle
//! names, once a shuffle permuted their slots (docs/compliance.md#driving; CR 400.7, 701.24).

use super::{Game, Layout, ext};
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
