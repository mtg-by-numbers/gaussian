//! `gx-scenario::run::engine::meld`: which handle names a melded permanent
//! and the cards it separates into (docs/compliance.md#driving; CR 701.42,
//! 713.8).
//!
//! The engine keeps the permanent in the slot of the card whose ability melds
//! it and frees the partner's slot. The compliance suite gives the permanent
//! to the partner's alias, which stays with the first card when the two part;
//! the partner's card is then a new object with no alias.

use super::{Bound, CoreEngine, Either, Game, Layout};
use gx_state::event::emit::pile::{PILE_MELD, comp_card, pile_comp};
use gx_state::store::{self, ObjRef};
use gx_state::zone;

/// The two cards of the melded permanent a handle names.
#[derive(Clone, Copy, Debug)]
pub(super) struct Meld {
    /// The card whose ability melds: the permanent's slot holds it again once
    /// the cards separate.
    first: u16,
    /// The other card, which separates into a slot of its own.
    partner: u16,
}

impl CoreEngine {
    /// Whether `handle` names a melded permanent, or the first of its cards
    /// once they are apart.
    pub fn names_meld(&mut self, handle: &str) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.names_meld(handle),
            Some(Either::N4(g)) => g.names_meld(handle),
            Some(Either::N8(g)) => g.names_meld(handle),
            None => false,
        }
    }

    /// The slots of the cards that left a melded permanent and that no handle
    /// names, in slot order (CR 713.8).
    pub fn loose_meld_cards(&mut self) -> Vec<usize> {
        match &mut self.game {
            Some(Either::N2(g)) => g.loose_meld_cards(),
            Some(Either::N4(g)) => g.loose_meld_cards(),
            Some(Either::N8(g)) => g.loose_meld_cards(),
            None => Vec::new(),
        }
    }
}

impl<G: Layout> Game<G> {
    fn names_meld(&mut self, h: &str) -> bool {
        self.follow_melds();
        self.melds.contains_key(h)
    }

    /// Names each permanent that melded since the last look, and follows each
    /// named one to its first card once its two cards are apart.
    pub(super) fn follow_melds(&mut self) {
        while let Some((h, part, cards)) = self.unnamed_merge() {
            self.melds.insert(h, cards);
            // The spell became a part of the permanent, which stays the object it was (CR 731.2c).
            self.pinned_handles.insert(part);
        }
        while let Some((permanent, cards)) = self.unnamed_meld() {
            let at = permanent.obj.slot;
            let r = self.g.regions();
            let gone = |b: &Bound| {
                let held = r.slots.get(usize::from(b.obj.slot));
                store::resolve(r.slots, b.obj).is_none() && held.is_none_or(|s| s.card != b.card)
            };
            let handle_of = |card: u16, at: &dyn Fn(&Bound) -> bool| {
                self.handles
                    .iter()
                    .find(|(h, b)| b.card == card && !self.pinned_handles.contains(*h) && at(b))
                    .map(|(h, _)| h.clone())
            };
            let first = handle_of(cards.first, &|b| b.obj.slot == at);
            let partner = handle_of(cards.partner, &gone);
            let (Some(first), Some(partner)) = (first, partner) else {
                return;
            };
            self.handles.insert(partner.clone(), permanent);
            self.melds.insert(partner, cards);
            // Pinned to the object the card was before it melded, which is gone.
            self.pinned_handles.insert(first);
        }
        let r = self.g.regions();
        for (h, m) in &self.melds {
            if let Some(b) = self.handles.get_mut(h)
                && let Some(s) = r.slots.get(usize::from(b.obj.slot))
                && s.card == m.first
                && !zone::bit(r.free, usize::from(b.obj.slot))
            {
                b.card = m.first;
            }
        }
    }

    /// The handles of a permanent of two merged cards and of the card that merged with it, and the two cards, the top
    /// one first: once they are apart, the permanent's handle goes with that one (CR 731.3).
    fn unnamed_merge(&mut self) -> Option<(String, String, Meld)> {
        if self.g.facts().piles.iter().all(|p| pile_comp(p, 0) == 0) {
            return None;
        }
        let names: Vec<String> = self.handles.keys().cloned().collect();
        let part = |g: &mut Self, h: &String| {
            !g.pinned_handles.contains(h) && !g.melds.contains_key(h) && g.became_a_part(h)
        };
        for h in names
            .iter()
            .filter(|h| part(self, h))
            .cloned()
            .collect::<Vec<_>>()
        {
            let Some(at) = self.follow(&h) else {
                continue;
            };
            let r = self.g.regions();
            let there = |b: &Bound| store::resolve(r.slots, b.obj).map(usize::from) == Some(at);
            let host = self
                .handles
                .iter()
                .find(|(o, b)| **o != h && there(b) && !self.melds.contains_key(*o));
            let Some(host) = host.map(|(o, _)| o.clone()) else {
                continue;
            };
            let row = usize::from(r.slots[at].pile).checked_sub(1)?;
            let pile = self.g.facts().piles.get(row).copied()?;
            if pile_comp(&pile, 2) != 0 {
                continue;
            }
            let [first, partner] = [0, 1].map(|i| comp_card(pile_comp(&pile, i)));
            return Some((host, h, Meld { first, partner }));
        }
        None
    }

    /// A melded permanent on the battlefield that no handle of [`Self::melds`]
    /// names yet, and its two cards (CR 701.42a).
    fn unnamed_meld(&mut self) -> Option<(Bound, Meld)> {
        let r = self.g.regions();
        let bf = zone::battlefield(r.n);
        let mut found = None;
        for &i in zone::segment(r.order, r.zones, r.index, bf) {
            let s = r.slots[usize::from(i)];
            let named = self.melds.keys().any(|h| {
                self.handles
                    .get(h)
                    .is_some_and(|b| b.obj.slot == i && b.card == s.card)
            });
            if s.pile != 0 && !named {
                found = Some((i, s.card, s.incarnation, usize::from(s.pile) - 1));
                break;
            }
        }
        let (slot, card, incarnation, row) = found?;
        let pile = self.g.facts().piles.get(row).copied()?;
        (pile.flags == PILE_MELD).then_some((
            Bound {
                obj: ObjRef { slot, incarnation },
                card,
            },
            Meld {
                first: comp_card(pile_comp(&pile, 0)),
                partner: comp_card(pile_comp(&pile, 1)),
            },
        ))
    }

    fn loose_meld_cards(&mut self) -> Vec<usize> {
        self.follow_melds();
        let r = self.g.regions();
        let apart = |(h, m): (&String, &Meld)| {
            let b = self.handles.get(h)?;
            let whole = (r.slots.get(usize::from(b.obj.slot)))
                .is_some_and(|s| s.pile != 0 && s.incarnation == b.obj.incarnation);
            (b.card == m.first && !whole).then_some(m.partner)
        };
        let cards: Vec<u16> = self.melds.iter().filter_map(apart).collect();
        if cards.is_empty() {
            return Vec::new();
        }
        let named = self.handles_by_slot();
        let r = self.g.regions();
        (0..r.slots.len())
            .filter(|&i| {
                !zone::bit(r.free, i) && cards.contains(&r.slots[i].card) && !named.contains_key(&i)
            })
            .collect()
    }
}
