//! `gx-scenario::run::engine::follow`: which of several equal cards a handle
//! names, once a shuffle permuted their slots (docs/compliance.md#driving; CR 400.7, 701.24).

use super::{Bound, Game, Layout, ext};
use crate::dsl::{Arg, Verb};
use gx_core::control::choose::departed;
use gx_state::event::emit::pile::{COMP_TOKEN, PILE_MELD, comp_card, comp_flags, pile_comp};
use gx_state::{store, zone};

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
        let merged = self.merged_with(&b);
        let r = self.g.regions();
        let held =
            |i: usize| !zone::bit(r.free, i) && r.slots.get(i).is_some_and(|s| s.card == b.card);
        let at = usize::from(b.obj.slot);
        if held(at) || merged {
            return Some(at);
        }
        let live: Vec<usize> = (0..r.slots.len())
            .filter(|&i| !zone::bit(r.free, i))
            .collect();
        let mut all: Vec<usize> = live.iter().copied().filter(|&i| held(i)).collect();
        if all.is_empty() {
            // It may lie under another card in a merged permanent (CR 731.2b).
            all = live;
            all.retain(|&i| self.lies_in(i, b.card));
        }
        // The only one left may be an equal card that is still there under a handle of its own (CR 800.4a).
        if let [one] = all[..]
            && (self.handles.iter())
                .any(|(k, o)| k != h && o.card == b.card && usize::from(o.obj.slot) == one)
        {
            return None;
        }
        self.unclaimed(h, &all)
    }

    /// Whether slot `at` holds a merged permanent that `card` is a part of (CR 731.2b), whichever card is on top.
    fn lies_in(&mut self, at: usize, card: u16) -> bool {
        let f = self.g.facts();
        let slot = f.slots.get(at);
        let Some(p) = slot.and_then(|s| f.piles.get(usize::from(s.pile.checked_sub(1)?))) else {
            return false;
        };
        let part = |c: u32| c != 0 && comp_flags(c) & COMP_TOKEN == 0 && comp_card(c) == card;
        p.flags != PILE_MELD && (0..10).any(|k| part(pile_comp(p, k)))
    }

    /// Whether the slot of `b` holds a merged permanent that is the object `b` names or that `b`'s card
    /// became a part of.
    fn merged_with(&mut self, b: &Bound) -> bool {
        let at = usize::from(b.obj.slot);
        let f = self.g.facts();
        let merged = f.slots.get(at).is_some_and(|s| s.pile != 0);
        merged && store::resolve(f.slots, b.obj).is_some() || self.lies_in(at, b.card)
    }

    /// Whether the card of `h` is a part of a merged permanent that was another object before: that one goes on
    /// (CR 731.2c), and its own handle names it.
    pub(super) fn became_a_part(&mut self, h: &str) -> bool {
        let Some((at, b)) = self.follow(h).zip(self.bound(h)) else {
            return false;
        };
        let f = self.g.facts();
        let pile = |s: &store::d01_store_identity_zones::Slot| {
            f.piles.get(usize::from(s.pile.checked_sub(1)?))
        };
        at != usize::from(b.obj.slot)
            && (f.slots.get(at).and_then(pile)).is_some_and(|p| p.flags != PILE_MELD)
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
