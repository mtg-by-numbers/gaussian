//! `gx-scenario::run::engine::mutant::commander`: the Commander mutations
//! (CR 903.6, 903.7, 903.8, 903.9a, 903.9b, 903.10a; 13 "Commander"). Each
//! edits the store outside `emit` after an action, or hides the commander
//! marker from one action: the tax count never moves, the 903.9a edge is
//! lost or re-armed, damage is dealt unmarked or the matrix summed, the 903.9b
//! entry is missing, or the start puts commanders in the library at 20
//! life. A fixture, never a game.

use super::super::{Game, Layout};
use super::Mutation;
use crate::run::Refusal;
use core::mem::offset_of;
use gx_state::event::emit::commander as cmdr;
use gx_state::event::facet;
use gx_state::store::d13_multiplayer::SeatCmdr;
use gx_state::zone;

group! {
    Commander;
    /// A cast from the command zone is never counted: no tax (CR 903.8).
    CommanderTaxIgnored,
    /// A commander put into a graveyard or exile is never offered the
    /// command zone: the pending-return bit is lost (CR 903.9a, 704.6d).
    CommanderReturnLost,
    /// The 903.9a offer is a pure zone test: a declined commander is
    /// offered again at every check (CR 903.9a).
    CommanderReturnRearmed,
    /// No 903.9b rules entry: a commander goes to a hand or a library (CR 903.9b).
    CommanderReplacementIgnored,
    /// Combat damage from a commander is not tallied (CR 903.10a, 704.6c).
    CommanderDamageIgnored,
    /// Commander damage is one total over every commander (CR 903.10a).
    CommanderDamageSummed,
    /// The game starts at 20 life (CR 903.7).
    CommanderLifeTwenty,
    /// Commanders start in their owners' libraries (CR 903.6).
    CommanderInLibrary,
    /// The deck check reads any deck size as legal (CR 903.5a).
    DeckSizeIgnored,
    /// The deck check reads any number of copies as legal (CR 903.5b).
    DeckCopiesIgnored,
    /// The deck check reads no colour identity (CR 903.5c).
    DeckIdentityIgnored,
    /// The commander atom is dropped from a compiled filter, so a target
    /// filter naming a commander matches every creature (CR 903.3d).
    CommanderAtomMatchesAnyCreature,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CommanderTaxIgnored, &["903.8"]),
    (M::CommanderReturnLost, &["903.9a", "704.6d"]),
    (M::CommanderReturnRearmed, &["903.9a"]),
    (M::CommanderReplacementIgnored, &["903.9b"]),
    (M::CommanderDamageIgnored, &["903.10a", "704.6c", "104.3j"]),
    (M::CommanderDamageSummed, &["903.10a"]),
    (M::CommanderLifeTwenty, &["903.7"]),
    (M::CommanderInLibrary, &["903.6", "408.1", "408.3"]),
    (M::DeckSizeIgnored, &["903.5a", "903.5", "702.124b"]),
    (M::DeckCopiesIgnored, &["903.5b", "903.5"]),
    (M::DeckIdentityIgnored, &["903.5c", "903.5"]),
    (M::CommanderAtomMatchesAnyCreature, &["903.3d"]),
];

const CASTS: usize = offset_of!(SeatCmdr, cmd_casts_0);
const FLAGS: usize = offset_of!(SeatCmdr, cmdr_flags);

impl<G: Layout> Game<G> {
    /// Before an action: CR 903.9b broken hides every commander marker
    /// outside the command zone, so no rules entry is indexed for the
    /// action; the marks come back after it. Returns (slot, marker) pairs.
    pub(in crate::run::engine) fn commander_before(&mut self) -> Vec<(usize, u8)> {
        // 903.10a broken: a commander on the battlefield deals its damage
        // unmarked, so the fold tallies nothing.
        let only_bf = match self.mutation {
            Mutation::CommanderReplacementIgnored => false,
            Mutation::CommanderDamageIgnored => true,
            _ => return Vec::new(),
        };
        let n = self.n();
        let r = self.g.regions();
        let hid: Vec<(usize, u8)> = (0..r.slots.len())
            .filter(|&i| !zone::bit(r.free, i))
            .filter_map(|i| r.slots.get(i).map(|s| (i, *s)))
            .filter(|(_, s)| cmdr::index_of(s.cmdr).is_some() && s.zone != zone::command(n))
            .filter(|(_, s)| !only_bf || s.zone == zone::battlefield(n))
            .map(|(i, s)| (i, s.cmdr))
            .collect();
        for &(si, _) in &hid {
            self.write_slot(si, |s| s.cmdr &= !3);
            self.touched(Some(si), None, facet::DESIGNATION);
        }
        hid
    }

    /// After an action: the Commander mutations' store edits.
    pub(in crate::run::engine) fn commander_after(&mut self, hid: &[(usize, u8)]) {
        for &(si, m) in hid {
            self.write_slot(si, |s| s.cmdr = (s.cmdr & !3) | m);
            self.touched(Some(si), None, facet::DESIGNATION);
        }
        let seats = self.seats as usize;
        match self.mutation {
            Mutation::CommanderTaxIgnored => {
                for s in 0..seats {
                    self.cmdr_byte(s, CASTS, 0);
                    self.cmdr_byte(s, CASTS + 1, 0);
                }
            }
            Mutation::CommanderReturnLost => {
                for s in 0..seats {
                    let f = self.g.regions().seats.get(s).map_or(0, cmdr::flags);
                    self.cmdr_byte(s, FLAGS, f & !(cmdr::return_bit(0) | cmdr::return_bit(1)));
                }
            }
            Mutation::CommanderReturnRearmed => self.rearm_returns(),
            Mutation::CommanderDamageSummed => {
                self.cmd_damage(|row| row.iter().map(|&c| u32::from(c)).sum::<u32>().min(255) as u8)
            }
            _ => {}
        }
    }

    /// CR 903.7 and 903.6 broken at the start: life 20, and each commander
    /// is put into its owner's library.
    pub(in crate::run::engine) fn commander_start_mutation(&mut self) -> Result<(), Refusal> {
        match self.mutation {
            Mutation::CommanderLifeTwenty => {
                for s in 0..self.seats as usize {
                    self.set_life(s, 20);
                }
            }
            Mutation::CommanderInLibrary => {
                let n = self.n();
                let moves: Vec<(u16, usize)> = {
                    let r = self.g.regions();
                    zone::segment(r.order, r.zones, r.index, zone::command(n))
                        .iter()
                        .filter_map(|&s| r.slots.get(s as usize).map(|x| (s, x.owner() as usize)))
                        .collect()
                };
                for (slot, owner) in moves {
                    let to = zone::library(owner);
                    self.move_slot_dirty(
                        slot as usize,
                        zone::command(n),
                        to,
                        zone::Pos::Bottom,
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// CR 903.9a broken into a pure zone test: every commander in a
    /// graveyard or exile has its pending-return bit set again.
    fn rearm_returns(&mut self) {
        let n = self.n();
        let marks: Vec<(usize, usize)> = {
            let r = self.g.regions();
            (0..r.slots.len())
                .filter(|&i| !zone::bit(r.free, i))
                .filter_map(|i| r.slots.get(i))
                .filter(|s| cmdr::returns_from(s.zone, n))
                .filter_map(|s| cmdr::index_of(s.cmdr).map(|k| (s.owner() as usize, k)))
                .collect()
        };
        for (owner, k) in marks {
            let f = self.g.regions().seats.get(owner).map_or(0, cmdr::flags);
            self.cmdr_byte(owner, FLAGS, f | cmdr::return_bit(k));
        }
    }

    /// Rewrites each victim's row of the damage matrix: every cell but the
    /// first is cleared and the first takes `f(row)` (one total).
    fn cmd_damage(&mut self, f: impl Fn(&[u8]) -> u8) {
        let seats = self.seats as usize;
        let row = 2 * self.n();
        let r = self.g.regions();
        for v in 0..seats {
            let Some(cells) = r.cmd_damage.get_mut(v * row..v * row + row) else {
                continue;
            };
            if cells.iter().all(|&c| c == 0) {
                continue;
            }
            let x = f(cells);
            cells.fill(0);
            if let Some(c) = cells.first_mut() {
                *c = x;
            }
        }
        for v in 0..seats {
            self.touched(None, Some(v), facet::CMDR_DAMAGE);
        }
    }

    fn cmdr_byte(&mut self, seat: usize, at: usize, v: u8) {
        let changed = self
            .g
            .regions()
            .seats
            .get_mut(seat)
            .and_then(|s| s.commander.get_mut(at))
            .is_some_and(|b| {
                let old = *b;
                *b = v;
                old != v
            });
        if changed {
            self.touched(None, Some(seat), facet::DESIGNATION | facet::CAST_TALLY);
        }
    }
}
