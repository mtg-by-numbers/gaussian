//! `gx-scenario::run::engine::mutant::moves`: the zone-move mutations
//! (400.3, 400.7, 121.1, 502.3, 504.1, 514.1, 608.2n): the store broken
//! after an action by moving cards back or on, outside `emit`. Moved out
//! of `mutant` unchanged, to keep that file under the line ratchet.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::zone::{self, Pos, ZoneKind, status};

group! {
    Moves;
    /// A draw takes the bottom card of the library (CR 121.1).
    DrawFromBottom,
    /// A zone change keeps the old object: its incarnation and its tapped,
    /// damage and counter fields stay (CR 400.7).
    MoveKeepsObject,
    /// A card bound for a library, hand or graveyard goes to its last
    /// controller's, not its owner's (CR 400.3).
    MoveToController,
    /// The draw step draws nothing (CR 504.1).
    NoTurnDraw,
    /// The untap step untaps every seat's permanents (CR 502.3).
    UntapEverySeat,
    /// Cleanup discards nothing (CR 514.1).
    NoCleanupDiscard,
    /// Cleanup removes no damage (CR 514.2).
    DamageStays,
    /// A resolved spell goes to exile, not its owner's graveyard (CR 608.2n).
    SpellExiled,
    /// A move from exile to exile or from the command zone to the command zone keeps the old object: its incarnation stays (CR 400.8, 400.10).
    SameZoneKeepsObject,
    /// A card that goes to a graveyard keeps the controller it had on the
    /// battlefield, so it is read as having one off the stack and the
    /// battlefield (CR 109.4).
    GraveyardHasController,
    /// A card bound for its owner's graveyard goes to its last controller's
    /// instead (CR 400.3).
    DiesToControllersYard,
    /// A permanent spell that resolves enters the battlefield under its
    /// card's owner's control, not the control of the player who controlled
    /// the spell (CR 110.2b).
    EntersUnderCardOwner,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::DrawFromBottom, &["121.1"]),
    (M::MoveKeepsObject, &["400.7"]),
    (M::MoveToController, &["400.3"]),
    (M::NoTurnDraw, &["504.1", "117.2c"]),
    (M::UntapEverySeat, &["502.3"]),
    (M::NoCleanupDiscard, &["514.1", "402.2"]),
    (M::DamageStays, &["514.2"]),
    (M::SpellExiled, &["608.2n", "404.1"]),
    (M::SameZoneKeepsObject, &["400.8", "400.10"]),
    (M::GraveyardHasController, &["109.4"]),
    (M::DiesToControllersYard, &["400.3"]),
    (M::EntersUnderCardOwner, &["110.2b"]),
];

/// The module each declared wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // Zone moves keep the old incarnation (`keep_objects`).
    (M::MoveKeepsObject, "gx-state::store"),
];

/// The kind and seat of a seat-owned zone (library, hand, graveyard).
fn owned(z: u8, seats: usize) -> Option<(ZoneKind, usize)> {
    (0..seats).find_map(|s| {
        [
            (ZoneKind::Library, zone::library(s)),
            (ZoneKind::Hand, zone::hand(s)),
            (ZoneKind::Graveyard, zone::graveyard(s)),
        ]
        .into_iter()
        .find(|(_, n)| *n == z)
        .map(|(k, _)| (k, s))
    })
}

fn owned_zone(k: ZoneKind, seat: usize) -> u8 {
    match k {
        ZoneKind::Library => zone::library(seat),
        ZoneKind::Hand => zone::hand(seat),
        _ => zone::graveyard(seat),
    }
}

impl<G: Layout> Game<G> {
    /// Breaks the store after an action under a `moves` mutation.
    pub(super) fn moves_after(&mut self, b: &Before) -> Result<(), Refusal> {
        match self.mutation {
            Mutation::MoveKeepsObject => self.keep_objects(b),
            Mutation::SameZoneKeepsObject => self.keep_same_zone(b),
            Mutation::DrawFromBottom => self.draw_from_bottom(b),
            Mutation::MoveToController => self.move_to_controller(b)?,
            Mutation::NoTurnDraw if b.decided => {
                self.undo_moves(b, ZoneKind::Library, ZoneKind::Hand)?;
            }
            Mutation::NoCleanupDiscard if b.decided => {
                self.undo_moves(b, ZoneKind::Hand, ZoneKind::Graveyard)?;
            }
            Mutation::DamageStays if b.decided => {
                for (s, old) in self.g.regions().slots.iter_mut().zip(&b.slots) {
                    if s.damage == 0 && s.zone == old.zone {
                        s.damage = old.damage;
                    }
                }
            }
            Mutation::UntapEverySeat if b.decided => self.untap_all(b),
            Mutation::SpellExiled if b.decided => self.exile_resolved(b)?,
            Mutation::GraveyardHasController => self.graveyard_has_controller(b),
            Mutation::DiesToControllersYard => self.dies_to_controller(b)?,
            Mutation::EntersUnderCardOwner => self.enters_under_owner(b),
            _ => {}
        }
        Ok(())
    }

    /// CR 109.4 broken: a card that reached a graveyard keeps the controller
    /// it had on the battlefield, so it reads as having one there.
    pub(super) fn graveyard_has_controller(&mut self, b: &Before) {
        let n = self.n();
        for (i, old) in b.slots.iter().enumerate() {
            let Some(s) = self.g.regions().slots.get_mut(i) else {
                continue;
            };
            if s.zone != old.zone && zone::kind(s.zone, n) == ZoneKind::Graveyard {
                s.set_controller(old.controller());
            }
        }
    }

    /// CR 400.3 broken: a card in a graveyard is put into its last
    /// controller's graveyard, not its owner's.
    pub(super) fn dies_to_controller(&mut self, b: &Before) -> Result<(), Refusal> {
        let n = self.n();
        let seats = self.seats as usize;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).copied() else {
                continue;
            };
            if now.zone == old.zone || zone::kind(now.zone, n) != ZoneKind::Graveyard {
                continue;
            }
            let ctl = usize::from(old.controller());
            if ctl >= seats || zone::graveyard(ctl) == now.zone {
                continue;
            }
            self.move_slot_dirty(i, now.zone, zone::graveyard(ctl), Pos::Top)?;
        }
        Ok(())
    }

    /// CR 110.2b broken: a permanent spell that resolves enters under the
    /// control of its card's owner, not its caster.
    pub(super) fn enters_under_owner(&mut self, b: &Before) {
        let n = self.n();
        for (i, old) in b.slots.iter().enumerate() {
            let Some(s) = self.g.regions().slots.get_mut(i) else {
                continue;
            };
            if zone::kind(s.zone, n) == ZoneKind::Battlefield
                && zone::kind(old.zone, n) == ZoneKind::Stack
            {
                s.set_controller(s.owner());
            }
        }
    }

    pub(super) fn keep_objects(&mut self, b: &Before) {
        let mut dirty = Vec::new();
        for (i, (s, old)) in self
            .g
            .regions()
            .slots
            .iter_mut()
            .zip(&b.slots)
            .enumerate()
        {
            if s.zone != old.zone && old.zone != zone::NONE && s.zone != zone::NONE {
                s.incarnation = old.incarnation;
                s.status = old.status;
                s.damage = old.damage;
                s.counters_0 = old.counters_0;
                s.counters_1 = old.counters_1;
                s.counters_2 = old.counters_2;
                dirty.push(i);
            }
        }
        for i in dirty {
            self.touched(
                Some(i),
                None,
                gx_state::event::facet::ZONE | gx_state::event::facet::CHARS_BASE,
            );
        }
    }

    /// Restores the old incarnation for same-zone moves in exile or the command
    /// zone (CR 400.8, 400.10).
    pub(super) fn keep_same_zone(&mut self, b: &Before) {
        let n = self.n();
        for (s, old) in self.g.regions().slots.iter_mut().zip(&b.slots) {
            if s.zone == old.zone
                && s.incarnation != old.incarnation
                && matches!(zone::kind(s.zone, n), ZoneKind::Exile | ZoneKind::Command)
            {
                s.incarnation = old.incarnation;
            }
        }
    }

    /// The drawn card takes the identity of the library's bottom card.
    pub(super) fn draw_from_bottom(&mut self, b: &Before) {
        let (Some(&top), Some(&bottom)) = (b.library.first(), b.library.last()) else {
            return;
        };
        let r = self.g.regions();
        let (t, m) = (top as usize, bottom as usize);
        let (Some(&a), Some(&c)) = (r.slots.get(t), r.slots.get(m)) else {
            return;
        };
        if t == m {
            return;
        }
        for (i, from) in [(t, c), (m, a)] {
            if let Some(s) = r.slots.get_mut(i) {
                s.card = from.card;
                s.face = from.face;
                s.cmdr = from.cmdr;
            }
        }
    }

    /// Moves every card that went into its owner's library, hand or
    /// graveyard from under another seat's control into that seat's instead.
    pub(super) fn move_to_controller(&mut self, b: &Before) -> Result<(), Refusal> {
        let seats = self.seats as usize;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).copied() else {
                continue;
            };
            let (ctl, own) = (usize::from(old.controller()), usize::from(now.owner()));
            if now.zone == old.zone || ctl == own || ctl >= seats {
                continue;
            }
            if let Some((k, _)) = owned(now.zone, seats) {
                self.move_slot_dirty(i, now.zone, owned_zone(k, ctl), Pos::Top)?;
            }
        }
        Ok(())
    }

    /// Puts back every card that went from a `from` zone to a `to` zone.
    pub(super) fn undo_moves(
        &mut self,
        b: &Before,
        from: ZoneKind,
        to: ZoneKind,
    ) -> Result<(), Refusal> {
        let seats = self.seats as usize;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(z) = self.g.regions().slots.get(i).map(|s| s.zone) else {
                continue;
            };
            let (Some((fk, _)), Some((tk, _))) = (owned(old.zone, seats), owned(z, seats)) else {
                continue;
            };
            if fk == from && tk == to {
                self.move_slot_dirty(i, z, old.zone, Pos::Top)?;
            }
        }
        Ok(())
    }

    /// Every card that went from the stack to a graveyard goes on to exile.
    pub(super) fn exile_resolved(&mut self, b: &Before) -> Result<(), Refusal> {
        let n = self.n();
        for (i, old) in b.slots.iter().enumerate() {
            let Some(z) = self.g.regions().slots.get(i).map(|s| s.zone) else {
                continue;
            };
            let to_gy = matches!(
                owned(z, self.seats as usize),
                Some((ZoneKind::Graveyard, _))
            );
            if old.zone == zone::stack(n) && to_gy {
                self.move_slot_dirty(i, z, zone::exile(n), Pos::Top)?;
            }
        }
        Ok(())
    }

    /// When the action untapped anything, every permanent untaps.
    pub(super) fn untap_all(&mut self, b: &Before) {
        let n = self.n();
        let r = self.g.regions();
        let untapped = r.slots.iter().zip(&b.slots).any(|(s, o)| {
            o.status & status::TAPPED != 0 && s.status & status::TAPPED == 0 && s.zone == o.zone
        });
        if !untapped {
            return;
        }
        for s in r.slots.iter_mut() {
            if s.zone == zone::battlefield(n) {
                s.status &= !status::TAPPED;
            }
        }
    }
}


