//! `gx-core::exec::discard::random`: `DISCARD` with [`RANDOM`]: cards discarded
//! at random (CR 701.9b).
//!
//! Each seat that discards does so in turn order from the active seat (CR 101.4),
//! from its hand as the op finds it. A seat holding no more than `n` cards
//! discards them all, and nothing is drawn (CR 609.3). Otherwise each of the `n`
//! cards is one random result among the cards of that hand not taken yet, in the
//! hand's zone order: a `Chance` row (`Purpose::Pick`, its bound the number of
//! those cards, its seat the hand's), as the same discard paid as a cost draws
//! (`control::activate::costs::random`). Nobody is asked, so nothing suspends.
//! Every seat's cards go in one batch, so a replacement or a trigger sees each
//! as it sees a chosen discard (CR 603.2c).
//!
//! Cost: none without the flag; with it, one pass over the hand for each card.

use gx_prog::filter::seats as seat_set;
use gx_prog::op::{Ctx, Opcode};
use gx_state::event::{EmitStore, Event, Purpose};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::Source;

use super::super::{Exec, ExecError};
use crate::control::activate::SLOT_WORDS;
use crate::control::combat::SlotSet;

/// `DISCARD`'s flag bit for "at random" (CR 701.9b), beside the seats it names.
pub(super) const RANDOM: u16 = 4;

/// Which seats a random discard is of.
#[derive(Clone, Copy)]
pub(super) enum Who {
    /// One seat.
    One(u8),
    /// Every seat still in the game, or with `false` all but the controller.
    Each(bool),
}

impl Exec<'_> {
    /// Discards `n` cards at random from the hand of each seat of `who` (module docs).
    pub(super) fn discard_random<G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        chance: &mut C,
        who: Who,
        n: usize,
        pc: u16,
    ) -> Result<(), ExecError> {
        // A card staged earlier in an open batch is still in the hand, and
        // could be drawn again.
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let all = match who {
            Who::One(seat) => return self.random_from(g, chance, seat, n, pc),
            Who::Each(all) => all,
        };
        let set = if all {
            seat_set::ALL
        } else {
            seat_set::OPPONENTS
        };
        // CR 101.4: the active player first, then in turn order.
        let n_seats = super::super::seats(g);
        let mut from = 0;
        while let Some(s) = self.first_seat(g, set, from) {
            self.random_from(g, chance, s as u8, n, pc)?;
            let active = self.ctx_of(Ctx::Active) as usize;
            from = (s as usize + n_seats - active % n_seats) % n_seats + 1;
        }
        Ok(())
    }

    /// `n` cards at random from the hand of `seat`, or the whole hand.
    fn random_from<G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        chance: &mut C,
        seat: u8,
        n: usize,
        pc: u16,
    ) -> Result<(), ExecError> {
        let h = {
            let r = g.regions();
            let z = zone::hand(usize::from(seat));
            zone::cards_in(r.order, r.zones, r.index, r.slots, z, r.n)
        };
        if h == 0 {
            return Ok(());
        }
        if n >= h {
            return self.discard_hand(g, seat, pc);
        }
        let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
        let mut taken: SlotSet = [0; SLOT_WORDS];
        for i in 0..n {
            let bound = (h - i) as u32;
            let (x, next) = self.chance(g, chance, Purpose::Pick, bound, pc)?;
            let row = Event::chance(0, Purpose::Pick, bound, x, C::FLAG).with_seat(seat);
            self.stage(row, pc)?;
            self.commit(0, next);
            // Engine point (CR 701.9b): wrong, the first card left goes, whatever was drawn.
            let x = if gx_state::mutant::on("random-discard-takes-first") {
                0
            } else {
                x
            };
            // Engine point (CR 701.9b): wrong, a card already taken can be drawn again.
            let again = gx_state::mutant::on("random-discard-repeats-a-card");
            let slot = {
                let r = g.regions();
                let seg = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
                seg.iter()
                    .copied()
                    .filter(|&s| {
                        r.slots
                            .get(usize::from(s))
                            .is_some_and(|sl| !zone::no_card(sl, r.n))
                            && (again || !holds(&taken, s))
                    })
                    .nth(x as usize)
            }
            .ok_or(ExecError::Operand {
                pc,
                op: Opcode::Discard,
            })?;
            if again && holds(&taken, slot) {
                continue;
            }
            if let Some(w) = taken.get_mut(usize::from(slot) / 32) {
                *w |= 1 << (slot % 32);
            }
            let incarnation =
                (g.regions().slots.get(usize::from(slot))).map_or(0, |s| s.incarnation);
            let o = ObjRef { slot, incarnation };
            self.stage(Event::zone_move(0, o.to_u32(), to, Cause::Discard), pc)?;
        }
        Ok(())
    }
}

/// Whether `set` holds slot `s`.
fn holds(set: &SlotSet, s: u16) -> bool {
    (set.get(usize::from(s) / 32)).is_some_and(|w| w >> (s % 32) & 1 != 0)
}
